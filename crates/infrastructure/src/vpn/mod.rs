//! The user's VPNs: [wireproxy](https://github.com/windtf/wireproxy) connects with a WireGuard file and passes on only what Riggy's tools send it. The system and its other programs notice nothing of it, and it needs no rights.

mod door;
mod files;
mod sites;
#[cfg(test)]
pub(crate) mod tests;

use std::io;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::ops::Range;
use std::os::unix::fs::symlink;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use aws_lc_rs::rand;
use riggy_domain::ports::Vpns as Port;

use crate::files::{folders, private_folder, replace_private};
use crate::processes::child::bound_child;
use door::{Door, gate};
use files::{changed, fault, name_server};

pub(crate) use sites::SiteGate;

/// How long wireproxy may take until it listens.
const START_LIMIT: Duration = Duration::from_secs(10);
const START_WATCH: Duration = Duration::from_millis(20);
/// How long a server may take to answer. The first try to connect may get lost.
const ANSWER: Duration = Duration::from_secs(7);
/// An answer counts for this long.
const FRESH: Duration = Duration::from_secs(60);
/// A VPN that has not worked is tried again after this, or as soon as its file has changed.
const AGAIN: Duration = Duration::from_secs(2 * 60);
/// It ends when nobody has used it for this long.
const IDLE: Duration = Duration::from_secs(5 * 60);
const IDLE_WATCH: Duration = Duration::from_secs(1);
/// How long a program may take to say what it wants.
const GREETING: Duration = Duration::from_secs(5);
const MOST_CONNECTIONS: usize = 256;
/// Between two tries when the system has no room for another connection.
const CROWDED: Duration = Duration::from_millis(100);
const USER: &str = "riggy";
/// Linux gives connections ports from 32768 on, so that none of these is taken while the VPN does not run.
const PORTS: Range<u16> = 20_000..32_768;
const TRIES: usize = 50;

/// Every VPN of the user, each with a program of its own while it is used.
pub struct Vpns {
    program: PathBuf,
    /// For the settings of the program.
    folder: PathBuf,
    /// How long a server may take to answer.
    patience: Duration,
    idle: Duration,
    tunnels: Mutex<Vec<Arc<Tunnel>>>,
}

struct Tunnel {
    file: PathBuf,
    /// Locked only for a moment, also while the VPN starts.
    door: Mutex<Door>,
    /// The port of the way in without a password, once somebody has needed it.
    gate: Mutex<Option<u16>>,
    state: Mutex<State>,
}

struct State {
    running: Option<Running>,
    /// When its server has answered the last time.
    answered: Option<Instant>,
    failed: Option<Failure>,
    open: usize,
    last_used: Instant,
}

struct Failure {
    since: Instant,
    /// How the file was at that time.
    changed: Option<SystemTime>,
    reason: String,
}

/// The program while it runs. Its thread ends it as soon as the sender is gone.
struct Running {
    changed: Option<SystemTime>,
    thread: Option<(Sender<()>, JoinHandle<()>)>,
    files: [PathBuf; 2],
}

/// The VPN stays at least as long as this.
pub struct VpnInUse(Arc<Tunnel>);

impl Vpns {
    pub fn new(program: PathBuf, folder: PathBuf) -> Self {
        // What an earlier Riggy has left there.
        let _ = std::fs::remove_dir_all(&folder);
        Self {
            program,
            folder,
            patience: ANSWER,
            idle: IDLE,
            tunnels: Mutex::default(),
        }
    }

    /// The files of all VPNs, and where each can be reached while it is used.
    pub(crate) fn addresses(&self) -> Vec<(PathBuf, String)> {
        let tunnels = self.tunnels.lock().unwrap();
        let addresses = tunnels.iter().map(|tunnel| {
            let address = tunnel.door.lock().unwrap().address();
            (tunnel.file.clone(), address)
        });
        addresses.collect()
    }

    /// Sees to it that the VPN of this file runs and that its server answers. The error is a reason without a full stop.
    pub(crate) fn used(&self, file: &str) -> Result<VpnInUse, String> {
        let tunnel = self.tunnel(folders::in_home(file.trim()))?;
        let mut state = tunnel.state.lock().unwrap();
        let changed = changed(&tunnel.file);
        if state.open > 0
            && state
                .running
                .as_ref()
                .is_some_and(|running| running.changed != changed)
        {
            return Err("its file has changed and the VPN is still in use".into());
        }
        if let Some(failed) = &state.failed
            && failed.since.elapsed() < AGAIN
            && failed.changed == changed
        {
            return Err(failed.reason.clone());
        }
        match self.answers(&tunnel, &mut state, changed) {
            Ok(()) => state.failed = None,
            Err(reason) => {
                if state.open == 0 {
                    state.running = None;
                }
                state.answered = None;
                state.failed = Some(Failure {
                    since: Instant::now(),
                    changed,
                    reason: reason.clone(),
                });
                return Err(reason);
            }
        }
        state.open += 1;
        drop(state);
        Ok(VpnInUse(tunnel))
    }

    fn tunnel(&self, file: PathBuf) -> Result<Arc<Tunnel>, String> {
        let mut tunnels = self.tunnels.lock().unwrap();
        if let Some(tunnel) = tunnels.iter().find(|tunnel| tunnel.file == file) {
            return Ok(tunnel.clone());
        }
        let tunnel = Arc::new(Tunnel {
            file,
            door: Mutex::new(Door::new()?),
            gate: Mutex::default(),
            state: Mutex::new(State {
                running: None,
                answered: None,
                failed: None,
                open: 0,
                last_used: Instant::now(),
            }),
        });
        tunnels.push(tunnel.clone());
        Ok(tunnel)
    }

    fn answers(
        &self,
        tunnel: &Arc<Tunnel>,
        state: &mut State,
        changed: Option<SystemTime>,
    ) -> Result<(), String> {
        let is_same = |running: &Running| running.changed == changed;
        let door = tunnel.door.lock().unwrap().clone();
        if !state.running.as_ref().is_some_and(is_same) || !door.has_own_listener() {
            if state.open > 0 {
                return Err("the running VPN no longer listens".into());
            }
            state.running = None;
            state.answered = None;
            if let Some(fault) = fault(&tunnel.file) {
                return Err(fault);
            }
            // Another program may have got the port meanwhile.
            if door.is_open() {
                *tunnel.door.lock().unwrap() = Door::new()?;
            }
            state.running = Some(self.started(tunnel, changed)?);
        }
        if state.answered.is_none_or(|time| time.elapsed() >= FRESH) {
            let door = tunnel.door.lock().unwrap().clone();
            door.try_out(name_server(&tunnel.file), self.patience)?;
            state.answered = Some(Instant::now());
        }
        Ok(())
    }

    /// Starts the program and returns once it listens.
    fn started(
        &self,
        tunnel: &Arc<Tunnel>,
        changed: Option<SystemTime>,
    ) -> Result<Running, String> {
        let door = tunnel.door.lock().unwrap().clone();
        let fault = |err: io::Error| err.to_string();
        private_folder(&self.folder).map_err(fault)?;
        // Another tunnel may pick the same port while this one is still starting or cleaning up.
        let number = u64::from_ne_bytes(random()?);
        let name = format!("{}-{number:016x}", door.port);
        // The user's path may hold characters that mean something in the settings. The key in the file stays where it is.
        let link = self.folder.join(format!("{name}.conf"));
        symlink(&tunnel.file, &link).map_err(fault)?;
        let settings = self.folder.join(format!("{name}.ini"));
        let text = format!(
            "WGConfig = {}\n\n[Socks5]\nBindAddress = 127.0.0.1:{}\nUsername = {USER}\nPassword = {}\n",
            link.display(),
            door.port,
            door.password
        );
        if let Err(err) = replace_private(&settings, &text) {
            let _ = std::fs::remove_file(&link);
            return Err(fault(err));
        }
        let mut command = Command::new(&self.program);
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
        let (watched, idle) = (Arc::downgrade(tunnel), self.idle);
        // The program ends with the thread that has started it, so that one waits for its end.
        let thread = std::thread::spawn(move || match bound_child(&mut command) {
            Ok(child) => watch(child, &sender, &ended, &watched, idle),
            Err(err) => drop(sender.send(format!("wireproxy does not start: {err}"))),
        });
        // From here on it ends with an error, too.
        let running = Running {
            changed,
            thread: Some((end, thread)),
            files: [link, settings],
        };
        let until = Instant::now() + START_LIMIT;
        while !door.has_own_listener() {
            match started.recv_timeout(START_WATCH) {
                Ok(reason) => return Err(reason),
                Err(_) if Instant::now() > until => return Err("wireproxy does not answer".into()),
                Err(_) => {}
            }
        }
        Ok(running)
    }
}

/// Keeps the program until nobody needs it any more, and returns when it has ended.
fn watch(
    mut child: Child,
    fault: &Sender<String>,
    ended: &Receiver<()>,
    tunnel: &Weak<Tunnel>,
    idle: Duration,
) {
    let begin = Instant::now();
    loop {
        // At first somebody waits for it.
        let time = match begin.elapsed() < START_LIMIT {
            true => START_WATCH,
            false => IDLE_WATCH,
        };
        if ended.recv_timeout(time) != Err(mpsc::RecvTimeoutError::Timeout) {
            break;
        }
        if let Ok(Some(_)) = child.try_wait() {
            let _ = fault.send("wireproxy has refused the WireGuard file".into());
            return;
        }
        let Some(tunnel) = tunnel.upgrade() else {
            break;
        };
        // Whoever holds the lock may be waiting for this thread.
        let Ok(mut state) = tunnel.state.try_lock() else {
            continue;
        };
        if state.running.is_some() && state.open == 0 && state.last_used.elapsed() >= idle {
            // End and clean up before another caller can use the same port.
            let _ = child.kill();
            let _ = child.wait();
            state.running = None;
            return;
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl Port for Vpns {
    fn keep(&self, files: &[&str]) -> Vec<Option<String>> {
        let files: Vec<_> = files.iter().map(|file| folders::in_home(file)).collect();
        // Those that are gone end outside of the lock.
        let gone: Vec<_> = {
            let mut tunnels = self.tunnels.lock().unwrap();
            let is_gone = |tunnel: &mut Arc<Tunnel>| !files.contains(&tunnel.file);
            tunnels.extract_if(.., is_gone).collect()
        };
        drop(gone);
        let faults = files.into_iter().map(|file| {
            let now = changed(&file);
            fault(&file).or_else(|| {
                let tunnel = self.tunnel(file).ok()?;
                // While it starts, nothing is known yet.
                let state = tunnel.state.try_lock().ok()?;
                let failed = state.failed.as_ref().filter(|failed| failed.changed == now);
                failed.map(|failed| failed.reason.clone())
            })
        });
        faults.collect()
    }
}

impl VpnInUse {
    /// Where it can be reached, with the password.
    pub(crate) fn address(&self) -> String {
        self.0.door.lock().unwrap().address()
    }

    /// The same for browsers, which cannot tell a password there. Only programs of the user get in.
    pub(crate) fn open_address(&self) -> Result<String, String> {
        let port = gate(&self.0, MOST_CONNECTIONS).map_err(|err| err.to_string())?;
        Ok(format!("socks5://127.0.0.1:{port}"))
    }
}

impl Drop for Tunnel {
    /// Whoever waits at the gate notices that it is gone.
    fn drop(&mut self) {
        if let Some(port) = *self.gate.lock().unwrap() {
            let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, port));
        }
    }
}

impl Drop for VpnInUse {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.open = state.open.saturating_sub(1);
        state.last_used = Instant::now();
        if state.open == 0 && state.failed.is_some() {
            state.running = None;
        }
    }
}

impl Drop for Running {
    /// Returns once the program has ended, because the next one needs the same port.
    fn drop(&mut self) {
        if let Some((end, thread)) = self.thread.take() {
            drop(end);
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
        for file in &self.files {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// On a port that other programs do not get by chance.
pub(crate) fn free_listener() -> Result<TcpListener, String> {
    let count = PORTS.end - PORTS.start;
    for _ in 0..TRIES {
        let port = PORTS.start + u16::from_be_bytes(random()?) % count;
        if let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, port)) {
            return Ok(listener);
        }
    }
    Err("this computer has no free port".into())
}

/// Random letters and digits that nobody can guess.
pub(crate) fn secret() -> Result<String, String> {
    let bytes = random::<32>()?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn random<const COUNT: usize>() -> Result<[u8; COUNT], String> {
    let mut bytes = [0; COUNT];
    rand::fill(&mut bytes).map_err(|_| "the system has no random numbers")?;
    Ok(bytes)
}
