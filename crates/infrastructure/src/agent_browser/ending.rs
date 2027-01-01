//! The end of the agent browser: it closes by itself after 5 minutes in which no page was open in it and nobody asked for it. Agents therefore never have to close it.
//!
//! A small program of its own sees to this, started together with the browser and gone with it, since Riggy may end earlier. Sign-ins survive the end, see `--restore-last-session` in `mod.rs`.
//!
//! The file `browser.state` connects both: its time says when somebody asked for the browser last, its text is a [`State`].

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime};

use rustix::process::{Pid, test_kill_process};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::port::Port;
use crate::web_pages::devtools::DevTools;

const IDLE: Duration = Duration::from_secs(5 * 60);
const LOOK: Duration = Duration::from_secs(15);
/// A download that has not grown for so long has stopped.
const DOWNLOAD: Duration = Duration::from_secs(60);
/// How long the browser may take to close; Vivaldi needs up to 4 seconds.
const CLOSING: Duration = Duration::from_secs(30);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum State {
    /// Only agents have used it since its start.
    Hidden,
    /// It has been brought to the front for the user.
    Shown,
    /// It closes at the moment, so nobody may rely on it any more.
    Ending,
}

const STATES: [(State, &str); 3] = [
    (State::Hidden, "hidden"),
    (State::Shown, "shown"),
    (State::Ending, "ending"),
];

/// Who has asked for the browser.
pub(super) struct Usage {
    file: PathBuf,
}

impl Usage {
    pub fn new(cache: &Path) -> Self {
        Self {
            file: cache.join("browser.state"),
        }
    }

    pub fn state(&self) -> State {
        let text = fs::read_to_string(&self.file).unwrap_or_default();
        let state = STATES.iter().find(|(_, name)| *name == text);
        state.map_or(State::Hidden, |(state, _)| *state)
    }

    pub fn set(&self, state: State) {
        let name = STATES.iter().find(|(known, _)| *known == state);
        self.written(name.map_or("", |(_, name)| name));
    }

    /// Somebody needs the browser now.
    pub fn note(&self) {
        let noted = File::options()
            .append(true)
            .open(&self.file)
            .and_then(|file| file.set_modified(SystemTime::now()));
        if noted.is_err() {
            self.written("");
        }
    }

    fn written(&self, text: &str) {
        let folder = self.file.parent().map_or(Ok(()), fs::create_dir_all);
        if let Err(err) = folder.and_then(|()| fs::write(&self.file, text)) {
            eprintln!("riggy: cannot note the use of the agent browser: {err}");
        }
    }

    fn last(&self) -> SystemTime {
        let changed = self.file.metadata().and_then(|data| data.modified());
        changed.unwrap_or(SystemTime::UNIX_EPOCH)
    }
}

/// Waits for the lock under which the browser starts and ends.
pub(super) fn locked(cache: &Path) -> io::Result<File> {
    fs::create_dir_all(cache)?;
    let file = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(cache.join("browser.lock"))?;
    file.lock()?;
    Ok(file)
}

/// The browser that a program of its own keeps an eye on.
#[derive(Serialize, Deserialize)]
pub(super) struct Watched {
    pub port: u16,
    pub profile: PathBuf,
    pub cache: PathBuf,
    /// Pages from an earlier time, which come back with every start, each with its number. They do not count as long as nobody has touched them or looked at the browser.
    pub left_over: Vec<(String, String)>,
}

impl Watched {
    /// Starts `watcher`, which calls [`watch`] and outlives this program.
    pub fn start(&self, watcher: &[OsString]) -> io::Result<()> {
        let Some((program, arguments)) = watcher.split_first() else {
            return Ok(());
        };
        let mut child = Command::new(program)
            .args(arguments)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut input) = child.stdin.take() {
            input.write_all(&serde_json::to_vec(self)?)?;
        }
        std::thread::spawn(move || child.wait());
        Ok(())
    }

    /// Returns once the browser has ended, by itself or closed from here.
    fn watch(mut self) {
        let usage = Usage::new(&self.cache);
        let port = Port(self.port);
        let mut seen = SystemTime::UNIX_EPOCH;
        loop {
            std::thread::sleep(LOOK);
            if usage.state() == State::Shown {
                self.left_over.clear();
            }
            match port.open_pages() {
                Ok(pages) if self.has_new(&pages) => seen = SystemTime::now(),
                Ok(_) => {}
                Err(err) if is_slow(&err) => continue,
                // It no longer runs.
                Err(_) => return,
            }
            if age(seen.max(usage.last())) >= IDLE && !self.downloads() && self.ended() {
                return;
            }
        }
    }

    fn has_new(&self, pages: &[(String, String)]) -> bool {
        pages.iter().any(|page| !self.left_over.contains(page))
    }

    /// Closes the browser, unless somebody has begun to use it in this moment.
    fn ended(&self) -> bool {
        let (usage, port) = (Usage::new(&self.cache), Port(self.port));
        let Ok(_lock) = locked(&self.cache) else {
            return false;
        };
        let is_used = || port.open_pages().is_ok_and(|pages| self.has_new(&pages));
        if age(usage.last()) < IDLE || is_used() {
            return false;
        }
        // Vivaldi goes on for seconds after its port has closed.
        let process = process(&self.profile);
        usage.set(State::Ending);
        if let Some(address) = port.address()
            && let Ok(devtools) = DevTools::over_socket(&address)
        {
            // The connection may end before the answer comes.
            let _ = devtools.call(None, "Browser.close", json!({}), Duration::from_secs(5));
        }
        let until = Instant::now() + CLOSING;
        while (port.address().is_some() || process.is_some_and(runs)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(100));
        }
        usage.set(State::Hidden);
        true
    }

    /// Whether a file is being downloaded, which the end of the browser would cut off. The browser's own list is no help: a download enters it late.
    fn downloads(&self) -> bool {
        let folders = download_folders(&self.profile);
        let files = folders
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok());
        files.flatten().flatten().any(|file| {
            let is_partial = file
                .path()
                .extension()
                .is_some_and(|end| end == "crdownload");
            let changed = || file.metadata().and_then(|data| data.modified());
            is_partial && changed().is_ok_and(|changed| age(changed) < DOWNLOAD)
        })
    }
}

/// What the program does that is started with the browser: it reads from `input` which one it is, and returns once that has ended.
pub fn watch(input: impl Read) -> io::Result<()> {
    let watched: Watched = serde_json::from_reader(input)?;
    watched.watch();
    Ok(())
}

/// Nothing if the clock was set back.
fn age(time: SystemTime) -> Duration {
    time.elapsed().unwrap_or_default()
}

fn is_slow(err: &ureq::Error) -> bool {
    match err {
        ureq::Error::Timeout(_) => true,
        ureq::Error::Io(err) => err.kind() == io::ErrorKind::TimedOut,
        _ => false,
    }
}

/// The browser that uses the profile, from its lock, a link to `host-number`.
fn process(profile: &Path) -> Option<Pid> {
    let lock = fs::read_link(profile.join("SingletonLock")).ok()?;
    let number = lock.to_str()?.rsplit_once('-')?.1.parse().ok()?;
    Pid::from_raw(number)
}

/// Whether the browser that uses the profile was started with these arguments. Chromium writes its command line anew, with spaces in between.
pub(super) fn has_arguments(profile: &Path, arguments: &[String]) -> bool {
    process(profile).is_some_and(|pid| {
        let path = format!("/proc/{}/cmdline", pid.as_raw_pid());
        fs::read(path).is_ok_and(|command| {
            let command = String::from_utf8_lossy(&command);
            arguments.iter().all(|wanted| command.contains(wanted))
        })
    })
}

fn runs(process: Pid) -> bool {
    test_kill_process(process).is_ok()
}

/// Where the browser puts downloads: the folder from its settings, the one in which the user saved last, and the user's usual one.
fn download_folders(profile: &Path) -> BTreeSet<PathBuf> {
    let mut folders = BTreeSet::new();
    folders.extend(std::env::home_dir().map(|home| home.join("Downloads")));
    let usual = Command::new("xdg-user-dir")
        .arg("DOWNLOAD")
        .stdin(Stdio::null())
        .output();
    if let Ok(usual) = usual {
        let usual = String::from_utf8_lossy(&usual.stdout);
        folders.extend(
            Some(usual.trim())
                .filter(|usual| !usual.is_empty())
                .map(Into::into),
        );
    }
    for part in fs::read_dir(profile).into_iter().flatten().flatten() {
        let Ok(text) = fs::read_to_string(part.path().join("Preferences")) else {
            continue;
        };
        let preferences: Value = serde_json::from_str(&text).unwrap_or_default();
        let named = ["download", "savefile"].map(|part| &preferences[part]["default_directory"]);
        folders.extend(
            named
                .iter()
                .filter_map(|folder| folder.as_str())
                .map(Into::into),
        );
    }
    folders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_use_is_noted_without_forgetting_the_state() {
        let folder = std::env::temp_dir().join(format!("riggy-usage-{}", std::process::id()));
        let usage = Usage::new(&folder);
        assert_eq!(usage.state(), State::Hidden);
        assert!(age(usage.last()) > IDLE);
        usage.set(State::Shown);
        let long_ago = SystemTime::now() - 2 * IDLE;
        let file = File::options().append(true).open(&usage.file).unwrap();
        file.set_modified(long_ago).unwrap();
        assert!(age(usage.last()) > IDLE);
        usage.note();
        assert!(age(usage.last()) < IDLE);
        assert_eq!(usage.state(), State::Shown);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_download_that_still_grows_is_found() {
        let profile = std::env::temp_dir().join(format!("riggy-loads-{}", std::process::id()));
        let _ = fs::remove_dir_all(&profile);
        let folder = profile.join("files");
        fs::create_dir_all(profile.join("Default")).unwrap();
        fs::create_dir_all(&folder).unwrap();
        let preferences = json!({ "savefile": { "default_directory": folder } });
        fs::write(profile.join("Default/Preferences"), preferences.to_string()).unwrap();
        assert!(download_folders(&profile).contains(&folder));
        let watched = Watched {
            port: 1,
            profile: profile.clone(),
            cache: profile.clone(),
            left_over: vec![("1".into(), "https://a.org".into())],
        };
        fs::write(folder.join("film.crdownload"), "a").unwrap();
        assert!(watched.downloads());
        let page = |url: &str| vec![("1".to_owned(), url.to_owned())];
        assert!(!watched.has_new(&page("https://a.org")));
        assert!(watched.has_new(&page("https://b.org")));
        fs::remove_dir_all(profile).unwrap();
    }
}
