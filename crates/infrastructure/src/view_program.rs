//! The program that shows Riggy, run by the core.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use riggy_domain::ports::ViewProgram;
use riggy_domain::settings::GraphicsCard;

use crate::child::bound_child;
use crate::graphics::driver;

/// How often to look whether the view has ended, and how often while it takes its leave.
const WATCH: Duration = Duration::from_secs(5);
const LEAVE_WATCH: Duration = Duration::from_millis(100);

/// How long a view that is switched off may take to leave by itself.
const PATIENCE: Duration = Duration::from_secs(10);

/// A view that is shown again may have ended without knowing it yet. For this long after that it is started anew.
const RETURN: Duration = Duration::from_secs(2);

pub struct GodotView {
    wishes: Sender<Option<GraphicsCard>>,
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

impl ViewProgram for GodotView {
    fn run(&self, card: Option<GraphicsCard>) {
        let _ = self.wishes.send(card);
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

    /// It keeps nothing that would have to be saved.
    fn end(mut self) {
        let _ = self.view.kill();
        let _ = self.view.wait();
    }
}

fn watch(program: &Path, patience: Duration, wishes: &Receiver<Option<GraphicsCard>>) {
    let mut running: Option<Running> = None;
    loop {
        let wish = wishes.recv_timeout(match &running {
            Some(Running {
                off: None,
                back: None,
                ..
            }) => WATCH,
            Some(_) => LEAVE_WATCH,
            None => Duration::MAX,
        });
        running = running.and_then(|mut now| {
            if now.has_ended() {
                return now.back.and_then(|_| Running::started(program, now.card));
            }
            if now.off.is_some_and(|since| since.elapsed() > patience) {
                now.end();
                return None;
            }
            now.back = now.back.filter(|since| since.elapsed() < RETURN);
            Some(now)
        });
        match wish {
            Ok(Some(card)) => {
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
            Ok(None) => {
                if let Some(now) = &mut running {
                    now.off.get_or_insert_with(Instant::now);
                    now.back = None;
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if let Some(now) = running {
                    now.end();
                }
                return;
            }
        }
    }
}

fn started(program: &Path, card: GraphicsCard) -> Option<Child> {
    let mut command = Command::new(program);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    if let Some(driver) = driver(card) {
        command.env("VK_DRIVER_FILES", driver);
    }
    bound_child(&mut command)
        .inspect_err(|err| {
            eprintln!("riggy: cannot start the view {}: {err}", program.display());
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_runs_once_until_it_is_switched_off_or_moved_to_another_card() {
        use std::os::unix::fs::PermissionsExt;
        let folder = std::env::temp_dir().join(format!("riggy-view-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (program, started) = (folder.join("view"), folder.join("started"));
        let script = format!(
            "#!/bin/sh\necho $$ >>{}\nexec sleep 60\n",
            started.display()
        );
        std::fs::write(&program, script).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        let until = |what: &dyn Fn() -> bool| {
            (0..500).any(|_| {
                std::thread::sleep(Duration::from_millis(10));
                what()
            })
        };
        let starts = || std::fs::read_to_string(&started).unwrap_or_default();

        let view = GodotView::with_patience(program, Duration::from_millis(300));
        let card = Some(GraphicsCard::PowerSaving);
        view.run(card);
        view.run(card);
        assert!(until(&|| starts().ends_with('\n')));
        let process = PathBuf::from("/proc").join(starts().trim());
        assert!(process.exists());
        // Shown again before it has left.
        view.run(None);
        view.run(card);
        std::thread::sleep(Duration::from_millis(600));
        assert!(process.exists());
        view.run(None);
        assert!(until(&|| !process.exists()));
        view.run(card);
        assert!(until(&|| starts().lines().count() == 2));
        view.run(Some(GraphicsCard::Strongest));
        assert!(until(&|| starts().lines().count() == 3));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
