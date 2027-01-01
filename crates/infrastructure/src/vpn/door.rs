//! The way into a VPN, which only Riggy's own programs may take.

use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::sites::{is_own, owner};
use super::{CROWDED, GREETING, Tunnel, USER, free_listener, secret};

/// Where programs of this computer reach a VPN. It stays the same also while the VPN does not run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Door {
    pub(super) port: u16,
    /// Other programs of this computer reach the port too.
    pub(super) password: String,
}

/// The port where programs of the user get in without a password. It is open for as long as the user has this VPN.
pub(super) fn gate(tunnel: &Arc<Tunnel>, most_connections: usize) -> io::Result<u16> {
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
pub(super) struct Greeting {
    pub(super) stream: TcpStream,
    pub(super) until: Instant,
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

pub(super) fn greeted(client: TcpStream) -> io::Result<Option<Greeting>> {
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

pub(super) fn relayed(mut client: TcpStream, mut vpn: TcpStream) -> io::Result<()> {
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

impl Door {
    pub(super) fn new() -> Result<Self, String> {
        let fault = |err: io::Error| err.to_string();
        let port = free_listener()?.local_addr().map_err(fault)?.port();
        let password = secret()?;
        Ok(Self { port, password })
    }

    /// The names of websites are looked up through the VPN as well.
    pub(super) fn address(&self) -> String {
        format!("socks5h://{USER}:{}@127.0.0.1:{}", self.password, self.port)
    }

    pub(super) fn is_open(&self) -> bool {
        TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok()
    }

    pub(super) fn has_own_listener(&self) -> bool {
        let owns = || -> io::Result<bool> {
            let connections = std::fs::read_to_string("/proc/net/tcp")?;
            let here = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
            let there = SocketAddr::from((Ipv4Addr::UNSPECIFIED, 0));
            Ok(owner(&connections, here, there) == Some(std::fs::metadata("/proc/self")?.uid()))
        };
        owns().unwrap_or(false)
    }

    /// A connection that is ready to be told where to go: SOCKS 5 with a password (RFC 1928 and 1929).
    pub(super) fn entered(&self, until: Instant) -> io::Result<Greeting> {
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
    pub(super) fn try_out(&self, behind: IpAddr, patience: Duration) -> Result<(), String> {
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
