//! Programs that Riggy starts and that must not outlive it.

use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

use rustix::process::{Signal, set_parent_process_death_signal};

/// Starts `command` so that the system ends it together with Riggy, even after a crash. The thread that calls this must live as long as Riggy, because the system watches the thread, not the program.
#[allow(unsafe_code)]
pub fn bound_child(command: &mut Command) -> io::Result<Child> {
    // SAFETY: between fork and exec only async-signal-safe functions are allowed; this is a single prctl call.
    unsafe {
        command.pre_exec(|| Ok(set_parent_process_death_signal(Some(Signal::TERM))?));
    }
    command.spawn()
}

/// Starts `command` on its own: it outlives this program and does not get the signals of its terminal.
pub fn start_detached(command: &mut Command) -> io::Result<()> {
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Someone has to take note of its end while this program runs.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// The file Riggy was started from: the AppImage, or else the program itself.
pub fn riggy_program() -> io::Result<PathBuf> {
    std::env::var_os("APPIMAGE").map_or_else(std::env::current_exe, |file| Ok(file.into()))
}

/// A program that belongs to Riggy: the one next to Riggy itself, or else the one of that name in `PATH`.
pub fn own_program(name: &str) -> PathBuf {
    std::env::current_exe()
        .map(|riggy| riggy.with_file_name(name))
        .ok()
        .filter(|program| program.exists())
        .unwrap_or_else(|| name.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_child_ends_with_the_thread_that_started_it() {
        let started = || bound_child(Command::new("sleep").arg("60")).unwrap();
        let mut child = std::thread::spawn(started).join().unwrap();
        assert!(!child.wait().unwrap().success());
    }
}
