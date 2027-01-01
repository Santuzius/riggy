//! The user's VPNs: [wireproxy](https://github.com/windtf/wireproxy) connects with a WireGuard file and passes on only what Riggy's tools send it. The system and its other programs notice nothing of it, and it needs no rights.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::ops::Range;
use std::os::unix::fs::{MetadataExt, symlink};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use aws_lc_rs::rand;
use riggy_domain::ports::Vpns as Port;

use crate::files::{folders, private_folder, replace_private};
use crate::processes::child::bound_child;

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

/// Where programs of this computer reach a VPN. It stays the same also while the VPN does not run.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Door {
    port: u16,
    /// Other programs of this computer reach the port too.
    password: String,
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

/// The port where programs of the user get in without a password. It is open for as long as the user has this VPN.
fn gate(tunnel: &Arc<Tunnel>, most_connections: usize) -> io::Result<u16> {
    let mut gate = tunnel.gate.lock().unwrap();
    if let Some(port) = *gate {
        return Ok(port);
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    let tunnel = Arc::downgrade(tunnel);
    std::thread::spawn(move || {
        let connections = Arc::new(());
        for client in listener.incoming() {
            let Some(tunnel) = tunnel.upgrade() else {
                return;
            };
            match client {
                Ok(client) if Arc::strong_count(&connections) <= most_connections => {
                    let door = tunnel.door.lock().unwrap().clone();
                    let connection = connections.clone();
                    std::thread::spawn(move || {
                        let _connection = connection;
                        let_in(client, &door)
                    });
                }
                Ok(_) => {}
                Err(_) => std::thread::sleep(CROWDED),
            }
        }
    });
    *gate = Some(port);
    Ok(port)
}

/// A greeting has one deadline, even if a peer reads or writes a byte at a time.
struct Greeting {
    stream: TcpStream,
    until: Instant,
}

fn time_left(until: Instant) -> io::Result<Duration> {
    let left = until.saturating_duration_since(Instant::now());
    if left.is_zero() {
        return Err(io::ErrorKind::TimedOut.into());
    }
    Ok(left)
}

impl Read for Greeting {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(time_left(self.until)?))?;
        self.stream.read(bytes)
    }
}

impl Write for Greeting {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.stream
            .set_write_timeout(Some(time_left(self.until)?))?;
        self.stream.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// Tells the password in place of this program, and then passes on everything until one side ends.
fn let_in(client: TcpStream, door: &Door) -> io::Result<()> {
    let Some(mut client) = greeted(client)? else {
        return Ok(());
    };
    let vpn = door.entered(client.until)?;
    client.write_all(&[5, 0])?;
    relayed(client.stream, vpn.stream)
}

fn greeted(client: TcpStream) -> io::Result<Option<Greeting>> {
    let until = Instant::now() + GREETING;
    if !is_own(&client)? {
        return Ok(None);
    }
    let mut client = Greeting {
        stream: client,
        until,
    };
    let mut greeting = [0; 2];
    client.read_exact(&mut greeting)?;
    let mut ways = vec![0; greeting[1].into()];
    client.read_exact(&mut ways)?;
    Ok((greeting[0] == 5 && ways.contains(&0)).then_some(client))
}

fn relayed(mut client: TcpStream, mut vpn: TcpStream) -> io::Result<()> {
    for stream in [&client, &vpn] {
        stream.set_read_timeout(None)?;
        stream.set_write_timeout(None)?;
        stream.set_nodelay(true)?;
    }
    let (mut asked, mut asking) = (client.try_clone()?, vpn.try_clone()?);
    std::thread::scope(|scope| {
        scope.spawn(move || {
            let _ = io::copy(&mut asked, &mut asking);
            // The answer may still be on its way.
            let _ = asking.shutdown(Shutdown::Write);
        });
        let _ = io::copy(&mut vpn, &mut client);
        for stream in [client, vpn] {
            let _ = stream.shutdown(Shutdown::Both);
        }
    });
    Ok(())
}

/// One loopback port for the agent browser. Its SOCKS request chooses a VPN by host.
pub(crate) struct SiteGate {
    pub(crate) port: u16,
    listener: Arc<TcpListener>,
    closed: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SiteGate {
    pub(crate) fn new(
        listener: TcpListener,
        vpn_for: impl Fn(&str) -> Option<VpnInUse> + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let port = listener.local_addr()?.port();
        let closed = Arc::new(AtomicBool::new(false));
        let stop = closed.clone();
        let choose = Arc::new(vpn_for);
        let listener = Arc::new(listener);
        let listening = listener.clone();
        let thread = std::thread::spawn(move || {
            let connections = Arc::new(());
            for client in listening.incoming() {
                if stop.load(Ordering::Acquire) {
                    break;
                }
                match client {
                    Ok(client) if Arc::strong_count(&connections) <= MOST_CONNECTIONS => {
                        let connection = connections.clone();
                        let choose = choose.clone();
                        std::thread::spawn(move || {
                            let _connection = connection;
                            let _ = site_request(client, &*choose);
                        });
                    }
                    Ok(_) => {}
                    Err(_) => std::thread::sleep(CROWDED),
                }
            }
        });
        Ok(Self {
            port,
            listener,
            closed,
            thread: Some(thread),
        })
    }
}

impl Drop for SiteGate {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Release);
        let _ = rustix::net::shutdown(&*self.listener, rustix::net::Shutdown::Both);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn site_request(client: TcpStream, vpn_for: &dyn Fn(&str) -> Option<VpnInUse>) -> io::Result<()> {
    let Some(mut client) = greeted(client)? else {
        return Ok(());
    };
    client.write_all(&[5, 0])?;
    let mut request = vec![0; 5];
    client.read_exact(&mut request)?;
    if request[..4] != [5, 1, 0, 3] || request[4] == 0 {
        return Ok(());
    }
    request.resize(5 + usize::from(request[4]) + 2, 0);
    client.read_exact(&mut request[5..])?;
    let host = std::str::from_utf8(&request[5..request.len() - 2])
        .map_err(|_| io::ErrorKind::InvalidData)?;
    let Some(vpn) = vpn_for(host) else {
        return client.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]);
    };
    // Starting the tunnel may take longer than the client's greeting.
    let mut upstream = vpn
        .0
        .door
        .lock()
        .unwrap()
        .entered(Instant::now() + GREETING)?;
    upstream.write_all(&request)?;
    let result = relayed(client.stream, upstream.stream);
    drop(vpn);
    result
}

/// Whether the program at the other end belongs to the same user as Riggy.
fn is_own(client: &TcpStream) -> io::Result<bool> {
    let connections = std::fs::read_to_string("/proc/net/tcp")?;
    let owner = owner(&connections, client.peer_addr()?, client.local_addr()?);
    Ok(owner == Some(std::fs::metadata("/proc/self")?.uid()))
}

/// The number of the user to whom the connection from `here` to `there` belongs, in the list of the system.
fn owner(connections: &str, here: SocketAddr, there: SocketAddr) -> Option<u32> {
    let written = |address: SocketAddr| match address {
        SocketAddr::V4(address) => {
            let number = u32::from_ne_bytes(address.ip().octets());
            Some(format!("{number:08X}:{:04X}", address.port()))
        }
        SocketAddr::V6(_) => None,
    };
    let is_listener = there.port() == 0;
    let (here, there) = (written(here)?, written(there)?);
    connections.lines().find_map(|line| {
        let parts: Vec<_> = line.split_whitespace().collect();
        let is_it = parts.get(1) == Some(&&*here)
            && parts.get(2) == Some(&&*there)
            && (!is_listener || parts.get(3) == Some(&"0A"));
        is_it.then(|| parts.get(7)?.parse().ok())?
    })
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

impl Door {
    fn new() -> Result<Self, String> {
        let fault = |err: io::Error| err.to_string();
        let port = free_listener()?.local_addr().map_err(fault)?.port();
        let password = secret()?;
        Ok(Self { port, password })
    }

    /// The names of websites are looked up through the VPN as well.
    fn address(&self) -> String {
        format!("socks5h://{USER}:{}@127.0.0.1:{}", self.password, self.port)
    }

    fn is_open(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
    }

    fn has_own_listener(&self) -> bool {
        let owns = || -> io::Result<bool> {
            let connections = std::fs::read_to_string("/proc/net/tcp")?;
            let here = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
            let there = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));
            Ok(owner(&connections, here, there) == Some(std::fs::metadata("/proc/self")?.uid()))
        };
        owns().unwrap_or(false)
    }

    /// A connection that is ready to be told where to go: SOCKS 5 with a password (RFC 1928 and 1929).
    fn entered(&self, until: Instant) -> io::Result<Greeting> {
        if !self.has_own_listener() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let stream = TcpStream::connect_timeout(&address, time_left(until)?)?;
        let mut stream = Greeting { stream, until };
        stream.write_all(&[5, 1, 2])?;
        let mut answer = [0; 2];
        stream.read_exact(&mut answer)?;
        if answer != [5, 2] || !is_own(&stream.stream)? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let length = |text: &str| u8::try_from(text.len()).unwrap_or_default();
        let mut sign_in = vec![1, length(USER)];
        sign_in.extend(USER.bytes());
        sign_in.push(length(&self.password));
        sign_in.extend(self.password.bytes());
        stream.write_all(&sign_in)?;
        stream.read_exact(&mut answer)?;
        if answer != [1, 0] {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(stream)
    }

    /// Whether the server at the other end answers. Any answer of the computer `behind` it will do, also that it refuses.
    fn try_out(&self, behind: IpAddr, patience: Duration) -> Result<(), String> {
        let asked = || -> io::Result<()> {
            let mut stream = self.entered(Instant::now() + patience)?;
            let mut wanted = vec![5, 1, 0];
            match behind {
                IpAddr::V4(address) => {
                    wanted.push(1);
                    wanted.extend(address.octets());
                }
                IpAddr::V6(address) => {
                    wanted.push(4);
                    wanted.extend(address.octets());
                }
            }
            wanted.extend(53_u16.to_be_bytes());
            stream.write_all(&wanted)?;
            stream.read_exact(&mut [0; 2])
        };
        asked().map_err(|_| "its server does not answer; maybe the file has expired".into())
    }
}

fn changed(file: &Path) -> Option<SystemTime> {
    file.metadata().and_then(|data| data.modified()).ok()
}

/// The computer that the file names for looking up names, which is behind the VPN. Without one a public one will do.
fn name_server(file: &Path) -> IpAddr {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let named = text.lines().find_map(|line| {
        let (name, value) = line.split_once('=')?;
        let is_it = name.trim().eq_ignore_ascii_case("dns");
        is_it
            .then(|| value.split(',').find_map(|part| part.trim().parse().ok()))
            .flatten()
    });
    named.unwrap_or(IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9)))
}

/// What is wrong with this WireGuard file, as far as one look shows it. The reason names nothing that stands in it.
fn fault(file: &Path) -> Option<String> {
    let text = match std::fs::read_to_string(file) {
        Ok(text) => text.to_lowercase(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            return Some("the file does not exist".into());
        }
        Err(err) => return Some(format!("the file cannot be read: {err}")),
    };
    let needed = ["[interface]", "privatekey", "[peer]", "endpoint"];
    let is_whole = needed.iter().all(|part| text.contains(part));
    (!is_whole).then(|| "this is no WireGuard file".into())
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

#[cfg(test)]
pub(crate) mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;

    /// Listens where its settings say, like wireproxy, and answers as if everything behind it refused. With "dead" in the WireGuard file nothing answers.
    const FAKE: &str = r#"#!/usr/bin/env python3
import pathlib, re, socketserver, sys
text = open(sys.argv[-1]).read()
file = open(re.search(r"WGConfig = (.*)", text)[1]).read()
if "refused" in file:
    sys.exit(1)

class Handler(socketserver.BaseRequestHandler):
    def handle(self):
        if not self.request.recv(3):
            return
        self.request.sendall(b"\5\2")
        self.request.recv(200)
        self.request.sendall(b"\1\0")
        self.request.recv(200)
        if "dead" not in file and not pathlib.Path(sys.argv[0]).with_name("down").exists():
            self.request.sendall(b"\5\5\0\1\0\0\0\0\0\0")

class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True

Server(("127.0.0.1", int(re.search(r"127.0.0.1:(\d+)", text)[1])), Handler).serve_forever()
"#;

    pub(crate) const WHOLE: &str =
        "[Interface]\nPrivateKey = a\nDNS = 10.2.0.1\n[Peer]\nEndpoint = b\n";

    /// VPNs with a program that only looks like wireproxy; none without Python.
    pub(crate) fn vpns(folder: &Path) -> Option<Vpns> {
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("Without Python this is not tested.");
            return None;
        }
        std::fs::create_dir_all(folder).unwrap();
        let program = folder.join("wireproxy");
        std::fs::write(&program, FAKE).unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        Some(Vpns::new(program, folder.join("vpn")))
    }

    fn folder(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("riggy-{name}-{}", std::process::id()))
    }

    fn until(holds: impl Fn() -> bool) {
        let limit = Instant::now() + Duration::from_secs(10);
        while !holds() {
            assert!(Instant::now() < limit, "it takes too long");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn each_vpn_runs_only_while_it_is_used() {
        let folder = folder("vpns");
        let Some(mut vpns) = vpns(&folder) else {
            return;
        };
        vpns.idle = Duration::from_millis(200);
        let files = ["a # 1.conf", "b.conf"].map(|name| folder.join(name));
        for file in &files {
            std::fs::write(file, WHOLE).unwrap();
        }
        let files = files.each_ref().map(|file| file.to_str().unwrap());
        assert_eq!(vpns.keep(&files), [None, None]);
        let doors = || -> Vec<Door> {
            let tunnels = vpns.tunnels.lock().unwrap();
            let doors = tunnels.iter().map(|t| t.door.lock().unwrap().clone());
            doors.collect()
        };
        assert!(!doors().iter().any(Door::is_open));
        let both = files.map(|file| vpns.used(file).unwrap());
        assert_eq!(doors().len(), 2);
        assert!(doors().iter().all(Door::is_open));
        std::thread::sleep(Duration::from_millis(400));
        assert!(doors().iter().all(Door::is_open));
        let before = vpns.addresses();
        let [a, b] = both;
        drop(a);
        until(|| !doors()[0].is_open());
        assert!(doors()[1].is_open());
        drop(b);
        // Used again, it is where it was.
        let again = vpns.used(files[0]).unwrap();
        assert_eq!(vpns.addresses(), before);
        // One that the user has taken out ends.
        let door = doors()[1].clone();
        vpns.keep(&files[..1]);
        until(|| !door.is_open());
        drop(again);
        drop(vpns);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_vpn_that_does_not_work_says_why() {
        let folder = folder("broken-vpns");
        let Some(mut vpns) = vpns(&folder) else {
            return;
        };
        vpns.patience = Duration::from_millis(500);
        let file = folder.join("proton.conf");
        let path = file.to_str().unwrap();
        let reason = || vpns.used(path).err().unwrap();
        assert!(reason().contains("does not exist"));
        std::fs::write(&file, "[Interface]\n").unwrap();
        assert!(reason().contains("no WireGuard file"));
        assert!(vpns.keep(&[path])[0].is_some());
        std::fs::write(&file, format!("{WHOLE}# refused")).unwrap();
        assert_eq!(vpns.keep(&[path]), [None]);
        assert!(reason().contains("refused"));
        // A changed file is tried at once.
        std::fs::write(&file, format!("{WHOLE}# dead")).unwrap();
        assert!(reason().contains("expired"));
        assert_eq!(vpns.keep(&[path]), [Some(reason())]);
        std::fs::write(&file, WHOLE).unwrap();
        vpns.used(path).unwrap();
        assert_eq!(vpns.keep(&[path]), [None]);
        drop(vpns);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn edited_files_and_failed_checks_leave_existing_leases_running() {
        let folder = folder("vpn-leases");
        let Some(mut vpns) = vpns(&folder) else {
            return;
        };
        vpns.patience = Duration::from_millis(300);
        let file = folder.join("a.conf");
        let name = file.to_str().unwrap();
        std::fs::write(&file, WHOLE).unwrap();
        let lease = vpns.used(name).unwrap();
        let door = lease.0.door.lock().unwrap().clone();
        let settings = |lease: &VpnInUse| {
            lease
                .0
                .state
                .lock()
                .unwrap()
                .running
                .as_ref()
                .unwrap()
                .files[1]
                .clone()
        };
        let ini = settings(&lease);
        assert_eq!(ini.metadata().unwrap().mode() & 0o777, 0o600);

        std::fs::write(folder.join("down"), "").unwrap();
        lease.0.state.lock().unwrap().answered = None;
        assert!(vpns.used(name).err().unwrap().contains("expired"));
        assert!(door.has_own_listener());
        assert!(ini.is_file());

        std::fs::write(&file, format!("{WHOLE}# changed")).unwrap();
        assert!(vpns.used(name).err().unwrap().contains("still in use"));
        assert!(door.has_own_listener());
        drop(lease);
        assert!(!door.is_open());
        assert!(!ini.exists());

        std::fs::remove_file(folder.join("down")).unwrap();
        let now = vpns.used(name).unwrap();
        assert_eq!(now.address(), door.address());
        assert_ne!(settings(&now), ini);
        assert!(settings(&now).is_file());
        drop(now);
        drop(vpns);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_socks_peer_must_choose_password_auth_and_reply_in_its_version() {
        for method in [[5, 0], [5, 2]] {
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
            let door = Door {
                port: listener.local_addr().unwrap().port(),
                password: "pass".into(),
            };
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    let (mut client, _) = listener.accept().unwrap();
                    client.set_read_timeout(Some(GREETING)).unwrap();
                    let mut offered = [0; 3];
                    client.read_exact(&mut offered).unwrap();
                    assert_eq!(offered, [5, 1, 2]);
                    client.write_all(&method).unwrap();
                    if method == [5, 2] {
                        let mut sign_in = [0; 12];
                        client.read_exact(&mut sign_in).unwrap();
                        assert_eq!(&sign_in, b"\x01\x05riggy\x04pass");
                        client.write_all(&[5, 0]).unwrap();
                    }
                    assert_eq!(client.read(&mut [0]).unwrap(), 0);
                });
                let entered = door.entered(Instant::now() + GREETING);
                assert!(
                    matches!(entered, Err(err) if err.kind() == io::ErrorKind::PermissionDenied)
                );
            });
        }
    }

    #[test]
    fn the_greeting_gets_one_deadline_for_all_its_bytes() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut server, _) = listener.accept().unwrap();
        server.write_all(&[5]).unwrap();
        let until = Instant::now() + Duration::from_millis(80);
        let mut greeting = Greeting {
            stream: client,
            until,
        };
        let mut bytes = [0; 2];
        assert!(greeting.read_exact(&mut bytes).is_err());
        assert_eq!(bytes[0], 5);
        server.write_all(&[2]).unwrap();
        assert_eq!(
            greeting.write_all(&[5, 0]).unwrap_err().kind(),
            io::ErrorKind::TimedOut
        );
    }

    #[test]
    fn the_gate_turns_away_connections_when_all_places_are_taken() {
        let folder = folder("busy-vpn-gate");
        let Some(vpns) = vpns(&folder) else {
            return;
        };
        let file = folder.join("a.conf");
        std::fs::write(&file, WHOLE).unwrap();
        let vpn = vpns.used(file.to_str().unwrap()).unwrap();
        let port = gate(&vpn.0, 1).unwrap();
        let connect = || {
            let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
            stream.set_read_timeout(Some(GREETING)).unwrap();
            stream
        };
        let mut first = connect();
        let mut later = connect();
        assert_eq!(later.read(&mut [0]).unwrap(), 0);
        first.write_all(&[5, 1, 0]).unwrap();
        let mut chosen = [0; 2];
        first.read_exact(&mut chosen).unwrap();
        assert_eq!(chosen, [5, 0]);
        drop(first);
        drop(vpn);
        drop(vpns);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn programs_of_the_user_get_in_without_a_password() {
        let folder = folder("vpn-gate");
        let Some(vpns) = vpns(&folder) else {
            return;
        };
        let file = folder.join("a.conf");
        std::fs::write(&file, WHOLE).unwrap();
        let vpn = vpns.used(file.to_str().unwrap()).unwrap();
        let address = vpn.open_address().unwrap();
        assert_eq!(vpn.open_address().unwrap(), address);
        let port = address.rsplit_once(':').unwrap().1.parse().unwrap();
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.set_read_timeout(Some(GREETING)).unwrap();
        stream.write_all(&[5, 1, 0]).unwrap();
        let mut answer = [0; 2];
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(answer, [5, 0]);
        // What comes now goes to the VPN and back.
        stream.write_all(&[5, 1, 0, 1, 1, 2, 3, 4, 0, 80]).unwrap();
        stream.read_exact(&mut answer).unwrap();
        assert_eq!(answer, [5, 5]);
        drop(vpn);
        vpns.keep(&[]);
        until(|| TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err());
        drop(vpns);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_system_tells_whose_connection_it_is() {
        let list = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 0100007F:C350 01 00000000:00000000 00:00000000 00000000     0        0 1\n   1: 0100007F:C350 0100007F:1F90 01 00000000:00000000 00:00000000 00000000  1000        0 2\n";
        let at = |port| SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        if cfg!(target_endian = "little") {
            assert_eq!(owner(list, at(50000), at(8080)), Some(1000));
            assert_eq!(owner(list, at(8080), at(50000)), Some(0));
        }
        assert_eq!(owner(list, at(50001), at(8080)), None);
    }

    #[test]
    fn the_name_server_is_taken_from_the_file() {
        let folder = folder("vpn-names");
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("a.conf");
        let server = |text: &str| {
            std::fs::write(&file, text).unwrap();
            name_server(&file).to_string()
        };
        assert_eq!(server("dns = corp.lan, 10.2.0.1, 10.2.0.2"), "10.2.0.1");
        assert_eq!(server("[Peer]"), "9.9.9.9");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
