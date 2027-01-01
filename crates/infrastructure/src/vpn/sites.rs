//! A proxy that chooses the VPN by website.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Instant;

use super::door::{greeted, relayed};
use super::{CROWDED, GREETING, MOST_CONNECTIONS, VpnInUse};

/// One loopback port for the agent browser. Its SOCKS request chooses a VPN by host.
pub(crate) struct SiteGate {
    pub(crate) port: u16,
    listener: Arc<TcpListener>,
    closed: Arc<AtomicBool>,
    pub(super) thread: Option<JoinHandle<()>>,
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
pub(super) fn is_own(client: &TcpStream) -> io::Result<bool> {
    let connections = std::fs::read_to_string("/proc/net/tcp")?;
    let owner = owner(&connections, client.peer_addr()?, client.local_addr()?);
    Ok(owner == Some(std::fs::metadata("/proc/self")?.uid()))
}

/// The number of the user to whom the connection from `here` to `there` belongs, in the list of the system.
pub(super) fn owner(connections: &str, here: SocketAddr, there: SocketAddr) -> Option<u32> {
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
