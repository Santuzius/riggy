//! The program that shows Riggy, run by the core.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::Duration;

use riggy_domain::ports::ViewProgram;

use crate::child::bound_child;

/// How often to look whether the view has ended.
const WATCH: Duration = Duration::from_secs(5);

pub struct GodotView {
    wishes: Sender<bool>,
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
    fn run(&self, on: bool) {
        let _ = self.wishes.send(on);
    }
}

fn watch(program: &PathBuf, wishes: &Receiver<bool>) {
    let mut child: Option<Child> = None;
    loop {
        let wish = wishes.recv_timeout(if child.is_some() {
            WATCH
        } else {
            Duration::MAX
        });
        if let Some(view) = &mut child
            && !matches!(view.try_wait(), Ok(None))
        {
            child = None;
        }
        match wish {
            Ok(true) if child.is_none() => {
                match bound_child(
                    Command::new(program)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null()),
                ) {
                    Ok(view) => child = Some(view),
                    Err(err) => {
                        eprintln!("riggy: cannot start the view {}: {err}", program.display());
                    }
                }
            }
            Ok(true) | Err(RecvTimeoutError::Timeout) => {}
            Ok(false) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut view) = child.take() {
                    // It keeps nothing that would have to be saved.
                    let _ = view.kill();
                    let _ = view.wait();
                }
                if wish.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_runs_once_until_it_is_switched_off() {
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
        view.run(true);
        view.run(true);
        assert!(until(&|| starts().ends_with('\n')));
        let process = PathBuf::from("/proc").join(starts().trim());
        assert!(process.exists());
        view.run(false);
        assert!(until(&|| !process.exists()));
        view.run(true);
        assert!(until(&|| starts().lines().count() == 2));
        std::fs::remove_dir_all(folder).unwrap();
    }
}
