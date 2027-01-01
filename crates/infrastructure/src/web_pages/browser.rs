//! The invisible browser that reads pages. It knows nothing of the user: its profile is empty and deleted with it, and every page gets a session of its own.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use serde_json::{Value, json};

use super::devtools::DevTools;
use crate::download;
use crate::packs::{Newest, Origin, Pack, Source};
use crate::processes::child::{bound_child, own_program};

/// How long it may take until it answers.
const START: Duration = Duration::from_secs(20);
/// Chrome's browser for programs, which has no window at all.
const SHELL: &str = "chrome-headless-shell";
/// The list of the newest versions of Chrome for programs.
const VERSIONS: &str = "https://googlechromelabs.github.io/chrome-for-testing/last-known-good-versions-with-downloads.json";
/// This computer in that list.
const PLATFORM: &str = if cfg!(target_arch = "aarch64") {
    "linux-arm64"
} else {
    "linux64"
};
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

/// The program of this computer that reads pages, if it has one.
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

/// The browser for reading as a part of its own in `folder`, for computers without any. It comes from Google, under whose terms of service it is, so Riggy does not pass it on. Each new version is tried with a profile in `trial_folder` first.
pub fn pack(folder: PathBuf, trial_folder: PathBuf) -> Pack {
    let origin = Origin {
        key: SHELL,
        name: "the browser for reading",
        source: Source::Makers(Arc::new(newest)),
        is_needless: || program().is_some(),
        trial: Arc::new(move |new| trial(&fetched(new), &trial_folder)),
        runs: true,
    };
    Pack::new(origin, None, folder)
}

/// The program in the folder of a version that Riggy has fetched.
pub(super) fn fetched(version: &Path) -> PathBuf {
    version.join(format!("{SHELL}-{PLATFORM}")).join(SHELL)
}

fn newest() -> Result<Newest, String> {
    let list: Value = serde_json::from_str(&download::text(VERSIONS)?)
        .map_err(|_| "the list of versions cannot be read")?;
    let (version, address) = stable(&list).ok_or("the list of versions does not name it")?;
    Ok(Newest {
        size: download::size(&address)?,
        version,
        address,
        sha256: None,
    })
}

/// The version for everybody, and its address.
fn stable(list: &Value) -> Option<(String, String)> {
    let stable = &list["channels"]["Stable"];
    let files = stable["downloads"][SHELL].as_array()?;
    let file = files.iter().find(|file| file["platform"] == PLATFORM)?;
    let address = file["url"].as_str()?;
    address.starts_with("https://").then_some(())?;
    Some((stable["version"].as_str()?.into(), address.into()))
}

/// Whether it starts here.
fn trial(program: &Path, folder: &Path) -> Result<(), String> {
    let output = Command::new(program).arg("--version").output();
    let output = output.map_err(|err| err.to_string())?;
    if !output.status.success() {
        return Err(missing(&String::from_utf8_lossy(&output.stderr)));
    }
    Browser::started(program, folder)
        .map(drop)
        .map_err(|reason| {
            // Ubuntu lets only programs that it knows do this.
            let limit =
                fs::read_to_string("/proc/sys/kernel/apparmor_restrict_unprivileged_userns");
            match limit {
                Ok(limit) if limit.trim() == "1" => {
                    "this system does not let it lock web pages in, so they could do harm".into()
                }
                _ => reason,
            }
        })
}

/// Why a program did not even begin, from what the system says about it.
fn missing(said: &str) -> String {
    let line = said.lines().next().unwrap_or("it does not start");
    match line.split_once("error while loading shared libraries: ") {
        Some((_, rest)) => {
            let library = rest.split(':').next().unwrap_or(rest);
            format!("the system lacks the library {library}")
        }
        None => line.into(),
    }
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
            // Calls between browsers would pass by a VPN and tell a website where this computer is.
            "--force-webrtc-ip-handling-policy=disable_non_proxied_udp",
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
    fn only_the_stable_version_for_this_computer_is_taken() {
        let list = |address: &str| {
            let files = json!([{"platform": "win64", "url": "https://a/w"}, {"platform": PLATFORM, "url": address}]);
            json!({"channels": {
                "Beta": {"version": "161.0.1.2", "downloads": {}},
                "Stable": {"version": "159.0.1.2", "downloads": {SHELL: files}},
            }})
        };
        let found = Some(("159.0.1.2".into(), "https://a/l".into()));
        assert_eq!(stable(&list("https://a/l")), found);
        assert_eq!(stable(&list("http://a/l")), None);
        assert_eq!(stable(&json!({})), None);
    }

    #[test]
    fn a_missing_library_is_named() {
        let said = "/a/b: error while loading shared libraries: libnss3.so: cannot open shared object file: No such file or directory\n";
        assert_eq!(missing(said), "the system lacks the library libnss3.so");
        assert_eq!(missing("No"), "No");
        assert_eq!(missing(""), "it does not start");
    }

    #[test]
    fn a_program_that_is_no_browser_is_an_error() {
        let folder = std::env::temp_dir().join(format!("riggy-browser-{}", std::process::id()));
        let started = Browser::started(Path::new("true"), &folder);
        let reason = started.err().unwrap();
        assert!(reason.contains("does not start"), "{reason}");
    }
}
