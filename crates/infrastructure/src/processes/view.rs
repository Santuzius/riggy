//! The program that shows Riggy, run by the core.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use riggy_domain::ports::ViewProgram;
use riggy_domain::settings::GraphicsCard;

use crate::processes::child::bound_child;
use crate::processes::graphics::driver;

/// How often to look whether the view has ended, and how often while it takes its leave.
const WATCH: Duration = Duration::from_secs(5);
const LEAVE_WATCH: Duration = Duration::from_millis(100);

/// How long a view that is switched off may take to leave by itself.
const PATIENCE: Duration = Duration::from_secs(10);

/// A view that is shown again may have ended without knowing it yet. For this long after that it is started anew.
const RETURN: Duration = Duration::from_secs(2);

/// Tells the view to show nothing but the settings.
pub const SETTINGS_VARIABLE: &str = "RIGGY_SETTINGS";

pub struct GodotView {
    wishes: Sender<Wish>,
}

impl GodotView {
    pub fn new(program: PathBuf) -> Self {
        Self::with_patience(program, PATIENCE)
    }

    fn with_patience(program: PathBuf, patience: Duration) -> Self {
        let (wishes, wished) = mpsc::channel();
        // The view is bound to this thread, which lives as long as Riggy.
        std::thread::spawn(move || watch(&program, patience, &wished));
        Self { wishes }
    }
}

enum Wish {
    Show(Option<GraphicsCard>),
    Settings,
}

impl ViewProgram for GodotView {
    fn run(&self, card: Option<GraphicsCard>) {
        let _ = self.wishes.send(Wish::Show(card));
    }

    fn open_settings(&self) {
        let _ = self.wishes.send(Wish::Settings);
    }
}

/// A view that runs, or should.
struct Running {
    card: GraphicsCard,
    view: Child,
    /// Since when it has been switched off, or shown again after that.
    off: Option<Instant>,
    back: Option<Instant>,
}

impl Running {
    fn started(program: &Path, card: GraphicsCard) -> Option<Self> {
        Some(Self {
            card,
            view: started(program, card)?,
            off: None,
            back: None,
        })
    }

    fn has_ended(&mut self) -> bool {
        !matches!(self.view.try_wait(), Ok(None))
    }

    /// Lets it take its leave from now on.
    fn switch_off(&mut self) {
        self.off.get_or_insert_with(Instant::now);
        self.back = None;
    }

    fn is_too_late(&self, patience: Duration) -> bool {
        self.off.is_some_and(|since| since.elapsed() > patience)
    }

    /// It keeps nothing that would have to be saved.
    fn end(mut self) {
        let _ = self.view.kill();
        let _ = self.view.wait();
    }
}

fn watch(program: &Path, patience: Duration, wishes: &Receiver<Wish>) {
    let mut running: Option<Running> = None;
    let mut settings: Option<Child> = None;
    loop {
        let wish = wishes.recv_timeout(match &running {
            None => Duration::MAX,
            Some(now) if now.off.is_none() && now.back.is_none() => WATCH,
            _ => LEAVE_WATCH,
        });
        running = running.and_then(|mut now| {
            if now.has_ended() {
                return now.back.and_then(|_| Running::started(program, now.card));
            }
            if now.is_too_late(patience) {
                now.end();
                return None;
            }
            now.back = now.back.filter(|since| since.elapsed() < RETURN);
            Some(now)
        });
        match wish {
            Ok(Wish::Show(Some(card))) => {
                running = match running {
                    Some(mut now) if now.card == card => {
                        if now.off.take().is_some() {
                            now.back = Some(Instant::now());
                        }
                        Some(now)
                    }
                    other => {
                        if let Some(before) = other {
                            before.end();
                        }
                        Running::started(program, card)
                    }
                }
            }
            Ok(Wish::Show(None)) => {
                if let Some(now) = &mut running {
                    now.switch_off();
                }
            }
            Ok(Wish::Settings) => {
                let is_open = settings
                    .as_mut()
                    .is_some_and(|window| matches!(window.try_wait(), Ok(None)));
                if !is_open {
                    settings = settings_window(program);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(view) = running {
                    view.end();
                }
                if let Some(mut window) = settings {
                    let _ = window.kill();
                    let _ = window.wait();
                }
                return;
            }
        }
    }
}

fn started(program: &Path, card: GraphicsCard) -> Option<Child> {
    let mut command = view_command(program, card);
    command.env_remove(SETTINGS_VARIABLE);
    child_of(program, &mut command)
}

/// It draws little, so the power-saving card does.
fn settings_window(program: &Path) -> Option<Child> {
    let mut command = view_command(program, GraphicsCard::PowerSaving);
    command.env(SETTINGS_VARIABLE, "1");
    child_of(program, &mut command)
}

fn view_command(program: &Path, card: GraphicsCard) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    if let Some(driver) = driver(card) {
        command.env("VK_DRIVER_FILES", driver);
    }
    command
}

fn child_of(program: &Path, command: &mut Command) -> Option<Child> {
    let program = program.display();
    bound_child(command)
        .inspect_err(|err| eprintln!("riggy: cannot start the view {program}: {err}"))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_runs_once_until_it_is_switched_off_or_moved_to_another_card() {
        let folder = std::env::temp_dir().join(format!("riggy-view-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (program, started) = (folder.join("view"), folder.join("started"));
        let script = format!(
            "#!/bin/sh\necho $$ >>{}\nexec sleep 60\n",
            started.display()
        );
        // Copied by another process: Linux runs no file that is open for writing, and the children of other tests inherit what this process has open.
        let text = folder.join("text");
        std::fs::write(&text, script).unwrap();
        let mut copy = Command::new("install");
        let copied = copy.args(["-m", "755"]).args([&text, &program]).status();
        assert!(copied.unwrap().success());
        let until = |what: &dyn Fn() -> bool| {
            (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                what()
            })
        };
        let starts = || std::fs::read_to_string(&started).unwrap_or_default();

        let view = GodotView::with_patience(program, Duration::from_millis(300));
        let mascot = GraphicsCard::PowerSaving;
        view.run(Some(mascot));
        view.run(Some(mascot));
        assert!(until(&|| starts().ends_with('\n')));
        let process = PathBuf::from("/proc").join(starts().trim());
        assert!(process.exists());
        // Shown again before it has left.
        view.run(None);
        view.run(Some(mascot));
        std::thread::sleep(Duration::from_millis(600));
        assert!(process.exists());
        view.run(None);
        assert!(until(&|| !process.exists()));
        view.run(Some(mascot));
        assert!(until(&|| starts().lines().count() == 2));
        let old_process = PathBuf::from("/proc").join(starts().lines().last().unwrap());
        view.run(Some(GraphicsCard::Strongest));
        assert!(until(&|| starts().lines().count() == 3));
        assert!(!old_process.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
