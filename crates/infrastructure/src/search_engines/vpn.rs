//! The VPN of the search: [wireproxy](https://github.com/windtf/wireproxy) connects with a WireGuard file of the user and passes on only what SearXNG sends it. The system and its other programs notice nothing of it, and it needs no rights.

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use super::secret;
use crate::files::{folders, replace};
use crate::processes::child::bound_child;

/// How long wireproxy may take until it listens.
const START_LIMIT: Duration = Duration::from_secs(10);
const START_WATCH: Duration = Duration::from_millis(20);

/// Where SearXNG finds the VPN. It knows this from its start on, also when the VPN is never needed.
pub(super) struct Door {
    port: u16,
    /// Other programs of this computer reach the port too.
    password: String,
}

impl Door {
    pub(super) fn new() -> Result<Self, String> {
        let listener =
            TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|err| err.to_string())?;
        let port = listener.local_addr().map_err(|err| err.to_string())?.port();
        Ok(Self {
            port,
            password: secret()?,
        })
    }

    /// The names of websites are looked up through the VPN as well.
    pub(super) fn address(&self) -> String {
        format!("socks5h://riggy:{}@127.0.0.1:{}", self.password, self.port)
    }

    fn is_open(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
    }
}

/// The VPN while it runs.
pub(super) struct Vpn {
    file: PathBuf,
    changed: Option<SystemTime>,
    /// Its thread ends it as soon as the sender is gone.
    thread: Option<(Sender<()>, JoinHandle<()>)>,
}

impl Drop for Vpn {
    /// Returns once it has ended, because the next one needs the same port.
    fn drop(&mut self) {
        if let Some((end, thread)) = self.thread.take() {
            drop(end);
            let _ = thread.join();
        }
    }
}

impl Vpn {
    /// Whether this one still runs, with the file as it is now.
    pub(super) fn serves(&self, file: &str, door: &Door) -> bool {
        let file = folders::in_home(file);
        self.file == file && self.changed == changed(&file) && door.is_open()
    }

    /// Starts `program` with this WireGuard file and returns once it listens; `folder` is for its settings.
    pub(super) fn started(
        program: &Path,
        file: &str,
        door: &Door,
        folder: &Path,
    ) -> Result<Self, String> {
        if let Some(fault) = fault(file) {
            return Err(fault);
        }
        let file = folders::in_home(file);
        // The user's path may hold characters that mean something in the settings. The key in the file stays where it is.
        let link = folder.join("vpn.conf");
        let _ = std::fs::remove_file(&link);
        symlink(&file, &link).map_err(|err| err.to_string())?;
        let settings = folder.join("wireproxy.conf");
        let text = format!(
            "WGConfig = {}\n\n[Socks5]\nBindAddress = 127.0.0.1:{}\nUsername = riggy\nPassword = {}\n",
            link.display(),
            door.port,
            door.password
        );
        replace(&settings, &text).map_err(|err| err.to_string())?;
        let mut command = Command::new(program);
        // What it reports could hold parts of the file, so nobody keeps it.
        command
            .arg("--silent")
            .arg("--config")
            .arg(&settings)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let (sender, started) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        // The program ends with the thread that has started it, so that one waits for its end.
        let thread = std::thread::spawn(move || {
            let mut child = match bound_child(&mut command) {
                Ok(child) => child,
                Err(err) => {
                    let _ = sender.send(format!("wireproxy does not start: {err}"));
                    return;
                }
            };
            while ended.recv_timeout(START_WATCH) == Err(mpsc::RecvTimeoutError::Timeout) {
                if let Ok(Some(_)) = child.try_wait() {
                    let _ = sender.send("wireproxy has refused the WireGuard file".into());
                    return;
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        let until = Instant::now() + START_LIMIT;
        while !door.is_open() {
            match started.recv_timeout(START_WATCH) {
                Ok(reason) => return Err(reason),
                Err(_) if Instant::now() > until => return Err("wireproxy does not answer".into()),
                Err(_) => {}
            }
        }
        Ok(Self {
            changed: changed(&file),
            file,
            thread: Some((end, thread)),
        })
    }
}

fn changed(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|data| data.modified()).ok()
}

/// What is wrong with this WireGuard file, as far as one look shows it. The reason names nothing that stands in it.
pub(super) fn fault(file: &str) -> Option<String> {
    let text = match std::fs::read_to_string(folders::in_home(file.trim())) {
        Ok(text) => text.to_lowercase(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Some("its WireGuard file does not exist".into());
        }
        Err(err) => return Some(format!("its WireGuard file cannot be read: {err}")),
    };
    let needed = ["[interface]", "privatekey", "[peer]", "endpoint"];
    let is_whole = needed.iter().all(|part| text.contains(part));
    (!is_whole).then(|| "the file chosen for it is no WireGuard file".into())
}
