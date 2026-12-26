//! The program that shows Riggy, run by the core.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use riggy_domain::ports::ViewProgram;
use riggy_domain::settings::{GraphicsCard, Stage};

use crate::files::rooms;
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
    has_room: bool,
}

impl GodotView {
    /// `room` is the pack with the room, if there is one.
    pub fn new(program: PathBuf, room: Option<PathBuf>) -> Self {
        Self::with_patience(program, room, PATIENCE)
    }

    fn with_patience(program: PathBuf, room: Option<PathBuf>, patience: Duration) -> Self {
        let (wishes, wished) = mpsc::channel();
        let has_room = room.is_some();
        let files = Files { program, room };
        // The view is bound to this thread, which lives as long as Riggy.
        std::thread::spawn(move || watch(&files, patience, &wished));
        Self { wishes, has_room }
    }
}

enum Wish {
    Stage(Option<Stage>),
    Settings,
}

struct Files {
    program: PathBuf,
    room: Option<PathBuf>,
}

impl ViewProgram for GodotView {
    fn run(&self, stage: Option<Stage>) {
        let _ = self.wishes.send(Wish::Stage(stage));
    }

    fn has_room(&self) -> bool {
        self.has_room
    }

    fn open_settings(&self) {
        let _ = self.wishes.send(Wish::Settings);
    }
}

/// A view that runs, or should.
struct Running {
    stage: Stage,
    view: Child,
    /// Since when it has been switched off, or shown again after that.
    off: Option<Instant>,
    back: Option<Instant>,
}

impl Running {
    fn started(files: &Files, stage: Stage) -> Option<Self> {
        Some(Self {
            stage,
            view: started(files, stage)?,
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

fn watch(files: &Files, patience: Duration, wishes: &Receiver<Wish>) {
    let mut running: Option<Running> = None;
    // Takes its leave while the next one is already there.
    let mut leaving: Option<Running> = None;
    let mut settings: Option<Child> = None;
    loop {
        let wish = wishes.recv_timeout(match (&running, &leaving) {
            (None, None) => Duration::MAX,
            (Some(now), None) if now.off.is_none() && now.back.is_none() => WATCH,
            _ => LEAVE_WATCH,
        });
        running = running.and_then(|mut now| {
            if now.has_ended() {
                return now.back.and_then(|_| Running::started(files, now.stage));
            }
            if now.is_too_late(patience) {
                now.end();
                return None;
            }
            now.back = now.back.filter(|since| since.elapsed() < RETURN);
            Some(now)
        });
        leaving = leaving.and_then(|mut last| {
            if last.has_ended() {
                return None;
            }
            if last.is_too_late(patience) {
                last.end();
                return None;
            }
            Some(last)
        });
        match wish {
            Ok(Wish::Stage(Some(stage))) => {
                running = match running {
                    Some(mut now) if now.stage == stage => {
                        if now.off.take().is_some() {
                            now.back = Some(Instant::now());
                        }
                        Some(now)
                    }
                    other => {
                        if let Some(mut before) = other {
                            // The mascot flies away while the room opens. A view that only changes the card does not know that it has to go.
                            if before.stage.in_room == stage.in_room {
                                before.end();
                            } else {
                                before.switch_off();
                                if let Some(last) = leaving.replace(before) {
                                    last.end();
                                }
                            }
                        }
                        Running::started(files, stage)
                    }
                }
            }
            Ok(Wish::Stage(None)) => {
                if let Some(now) = &mut running {
                    now.switch_off();
                }
            }
            Ok(Wish::Settings) => {
                let is_open = settings
                    .as_mut()
                    .is_some_and(|window| matches!(window.try_wait(), Ok(None)));
                if !is_open {
                    settings = settings_window(files);
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                for view in [running, leaving].into_iter().flatten() {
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

fn started(files: &Files, stage: Stage) -> Option<Child> {
    let mut command = view_command(files, stage.card);
    command.env_remove(SETTINGS_VARIABLE);
    match &files.room {
        Some(room) if stage.in_room => command.env(rooms::VARIABLE, room),
        _ => command.env_remove(rooms::VARIABLE),
    };
    child_of(files, &mut command)
}

/// It draws little, so the power-saving card does.
fn settings_window(files: &Files) -> Option<Child> {
    let mut command = view_command(files, GraphicsCard::PowerSaving);
    command.env_remove(rooms::VARIABLE);
    command.env(SETTINGS_VARIABLE, "1");
    child_of(files, &mut command)
}

fn view_command(files: &Files, card: GraphicsCard) -> Command {
    let mut command = Command::new(&files.program);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    if let Some(driver) = driver(card) {
        command.env("VK_DRIVER_FILES", driver);
    }
    command
}

fn child_of(files: &Files, command: &mut Command) -> Option<Child> {
    let program = files.program.display();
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
            "#!/bin/sh\necho $$ $RIGGY_ROOM >>{}\nexec sleep 60\n",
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

        let room = Some(PathBuf::from("/a/room.pck"));
        let view = GodotView::with_patience(program, room, Duration::from_millis(300));
        let mascot = Stage {
            in_room: false,
            card: GraphicsCard::PowerSaving,
        };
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
        let strongest = Stage {
            card: GraphicsCard::Strongest,
            ..mascot
        };
        view.run(Some(strongest));
        assert!(until(&|| starts().lines().count() == 3));
        let mascot = starts().lines().last().unwrap().trim().to_owned();
        let mascot = PathBuf::from("/proc").join(mascot);
        // The mascot has a moment to leave while the room is already there.
        view.run(Some(Stage {
            in_room: true,
            ..strongest
        }));
        assert!(until(&|| starts().lines().count() == 4));
        assert!(starts().trim().ends_with("/a/room.pck"));
        assert!(mascot.exists());
        assert!(until(&|| !mascot.exists()));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
