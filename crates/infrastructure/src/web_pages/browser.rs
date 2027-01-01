//! The invisible browser that reads pages. It knows nothing of the user: its profile is empty and deleted with it, and every page gets a session of its own.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use super::devtools::DevTools;
use crate::processes::child::{bound_child, own_program};

/// How long it may take until it answers.
const START: Duration = Duration::from_secs(20);
/// Chrome's browser for programs, which has no window at all.
const SHELL: &str = "chrome-headless-shell";
/// Installed browsers that can do it as well. Vivaldi cannot: it does not draw tabs that nobody looks at, so that long lists end early.
const INSTALLED: [&str; 9] = [
    "google-chrome",
    "google-chrome-stable",
    "chromium",
    "chromium-browser",
    "brave",
    "brave-browser",
    "brave-browser-stable",
    "microsoft-edge",
    "microsoft-edge-stable",
];
/// It answers over the pipes 3 and 4, which the shell makes of its input and output. What the browser reports itself goes nowhere.
const WITH_PIPES: &str = r#"exec 3<&0 4>&1 </dev/null >/dev/null 2>&1; exec "$@""#;

pub(super) struct Browser {
    pub devtools: Arc<DevTools>,
    /// As it introduces itself to websites: with its real version, without the word "Headless".
    pub name: String,
    /// It ends when this is gone.
    _end: Sender<()>,
}

/// The program that reads pages, if this computer has one.
pub(super) fn program() -> Option<PathBuf> {
    let shell = own_program(SHELL);
    if shell.is_absolute() {
        return Some(shell);
    }
    let folders = std::env::var_os("PATH")?;
    std::iter::once(SHELL)
        .chain(INSTALLED)
        .find_map(|name| std::env::split_paths(&folders).find_map(|folder| file(&folder, name)))
}

fn file(folder: &Path, name: &str) -> Option<PathBuf> {
    Some(folder.join(name)).filter(|program| program.is_file())
}

impl Browser {
    /// Starts it with a profile in `folder`, which is emptied before and deleted afterwards.
    pub fn started(program: &Path, folder: &Path) -> Result<Self, String> {
        let fault = |err: std::io::Error| err.to_string();
        let _ = fs::remove_dir_all(folder);
        fs::create_dir_all(folder).map_err(fault)?;
        let mut command = command(program, folder);
        let (sender, pipes) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let profile = folder.to_owned();
        // The program ends with the thread that has started it, so that one waits for its end.
        std::thread::spawn(move || {
            let mut child = match bound_child(&mut command) {
                Ok(child) => child,
                Err(err) => {
                    let _ = sender.send(Err(err.to_string()));
                    return;
                }
            };
            let ends = child.stdin.take().zip(child.stdout.take());
            let _ = sender.send(ends.ok_or_else(|| "it has no pipes".into()));
            wait_for_end(&ended);
            let _ = child.kill();
            let _ = child.wait();
            let _ = fs::remove_dir_all(profile);
        });
        let (input, output) = pipes.recv().map_err(|err| err.to_string())??;
        let devtools = Arc::new(DevTools::over_pipes(input, output));
        let version = devtools
            .call(None, "Browser.getVersion", json!({}), START)
            .map_err(|reason| format!("the browser for reading does not start: {reason}"))?;
        Ok(Self {
            name: introduction(&version),
            devtools,
            _end: end,
        })
    }
}

/// Returns when the other end is gone.
fn wait_for_end(ended: &Receiver<()>) {
    while ended.recv().is_ok() {}
}

fn introduction(version: &Value) -> String {
    let name = version["userAgent"].as_str().unwrap_or_default();
    name.replace("HeadlessChrome", "Chrome")
}

fn command(program: &Path, folder: &Path) -> Command {
    let mut command = Command::new("sh");
    command
        .args(["-c", WITH_PIPES, "sh"])
        .arg(program)
        .args([
            "--headless",
            "--remote-debugging-pipe",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-component-update",
            "--disable-default-apps",
            "--disable-sync",
            "--disable-gpu",
            "--disable-dev-shm-usage",
            // A page that nobody sees is drawn like any other, so that long lists go on.
            "--disable-renderer-backgrounding",
            "--disable-background-timer-throttling",
            "--disable-backgrounding-occluded-windows",
            "--hide-scrollbars",
            "--mute-audio",
        ])
        .arg(format!(
            "--user-data-dir={}",
            folder.join("profile").display()
        ))
        // Chromium puts a socket there, whose path must not be long.
        .env("TMPDIR", folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_browser_does_not_say_that_it_has_no_window() {
        let version = json!({"userAgent": "Mozilla/5.0 HeadlessChrome/156.0.0.0 Safari/537.36"});
        let name = introduction(&version);
        assert_eq!(name, "Mozilla/5.0 Chrome/156.0.0.0 Safari/537.36");
    }

    #[test]
    fn a_program_that_is_no_browser_is_an_error() {
        let folder = std::env::temp_dir().join(format!("riggy-browser-{}", std::process::id()));
        let started = Browser::started(Path::new("true"), &folder);
        let reason = started.err().unwrap();
        assert!(reason.contains("does not start"), "{reason}");
    }
}
