//! The program that shows Riggy, run by the core.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use riggy_domain::ports::ViewProgram;
use riggy_domain::settings::GraphicsCard;

use crate::child::bound_child;
use crate::graphics::driver;

/// How often to look whether the view has ended.
const WATCH: Duration = Duration::from_secs(5);

pub struct GodotView {
    wishes: Sender<Option<GraphicsCard>>,
}

impl GodotView {
    pub fn new(program: PathBuf) -> Self {
        let (wishes, wished) = mpsc::channel();
        // The view is bound to this thread, which lives as long as Riggy.
        std::thread::spawn(move || watch(&program, &wished));
        Self { wishes }
    }
}

impl ViewProgram for GodotView {
    fn run(&self, card: Option<GraphicsCard>) {
        let _ = self.wishes.send(card);
    }
}

fn watch(program: &Path, wishes: &Receiver<Option<GraphicsCard>>) {
    let mut running: Option<(GraphicsCard, Child)> = None;
    loop {
        let wish = wishes.recv_timeout(if running.is_some() {
            WATCH
        } else {
            Duration::MAX
        });
        if let Some((_, view)) = &mut running
            && !matches!(view.try_wait(), Ok(None))
        {
            running = None;
        }
        let wanted = match wish {
            Ok(wanted) => wanted,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => None,
        };
        if running.as_ref().map(|(card, _)| *card) != wanted {
            if let Some((_, mut view)) = running.take() {
                // It keeps nothing that would have to be saved.
                let _ = view.kill();
                let _ = view.wait();
            }
            running = wanted.and_then(|card| Some((card, started(program, card)?)));
        }
        if wish.is_err() {
            return;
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

        let view = GodotView::new(program);
        let card = Some(GraphicsCard::PowerSaving);
        view.run(card);
        view.run(card);
        assert!(until(&|| starts().ends_with('\n')));
        let process = PathBuf::from("/proc").join(starts().trim());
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
