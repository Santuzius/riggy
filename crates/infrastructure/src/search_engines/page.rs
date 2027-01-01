//! SearXNG's own page for the user's browser. Riggy keeps its port and passes everything on, so SearXNG runs only while someone searches, as it does for agents.

use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riggy_domain::ports::SearchPage as Port;
use riggy_domain::search::PageState;

use super::{SearxNg, vpn};

/// How long a connection may be silent. Browsers open some that they never use.
const PATIENCE: Duration = Duration::from_secs(60);

pub struct SearchPage {
    searxng: Arc<SearxNg>,
    door: Mutex<Option<Door>>,
}

/// The port while it is Riggy's.
struct Door {
    port: u16,
    is_closed: Arc<AtomicBool>,
}

impl SearchPage {
    pub fn new(searxng: Arc<SearxNg>) -> Self {
        Self {
            searxng,
            door: Mutex::default(),
        }
    }

    fn opened(&self, port: u16) -> io::Result<Door> {
        // Only for programs on this computer.
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
        let port = listener.local_addr()?.port();
        let is_closed = Arc::<AtomicBool>::default();
        let (searxng, closed) = (self.searxng.clone(), is_closed.clone());
        std::thread::spawn(move || {
            for visitor in listener.incoming() {
                if closed.load(Ordering::Relaxed) {
                    return;
                }
                let Ok(visitor) = visitor else {
                    // Such as too many open files.
                    std::thread::sleep(Duration::from_millis(100));
                    continue;
                };
                let searxng = searxng.clone();
                // A browser that goes away in between is no fault.
                std::thread::spawn(move || drop(pass_on(visitor, &searxng)));
            }
        });
        Ok(Door { port, is_closed })
    }
}

impl Port for SearchPage {
    fn vpn_fault(&self, file: &str) -> Option<String> {
        vpn::fault(file)
    }

    fn keep(&self, port: Option<u16>) -> PageState {
        let mut door = self.door.lock().unwrap();
        if door.as_ref().map(|door| door.port) != port {
            *door = None;
        }
        self.searxng
            .in_browser
            .store(port.is_some(), Ordering::Relaxed);
        match port {
            None => PageState::Closed,
            Some(_) if door.is_some() => PageState::Open,
            Some(port) => match self.opened(port) {
                Ok(opened) => {
                    *door = Some(opened);
                    PageState::Open
                }
                Err(err) if err.kind() == io::ErrorKind::AddrInUse => {
                    PageState::Blocked("another program uses it".into())
                }
                Err(err) => PageState::Blocked(err.to_string()),
            },
        }
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        self.is_closed.store(true, Ordering::Relaxed);
        // Wakes the thread that waits for visitors.
        let address = (Ipv4Addr::LOCALHOST, self.port).into();
        let _ = TcpStream::connect_timeout(&address, Duration::from_secs(1));
    }
}

/// Connects the visitor with SearXNG until one of them has finished.
fn pass_on(mut visitor: TcpStream, searxng: &SearxNg) -> io::Result<()> {
    visitor.set_read_timeout(Some(PATIENCE))?;
    visitor.set_write_timeout(Some(PATIENCE))?;
    let mut first = [0; 8192];
    // Only a request starts SearXNG, not a connection alone.
    let length = visitor.read(&mut first)?;
    if length == 0 {
        return Ok(());
    }
    let _use = match searxng.used() {
        Ok(used) => used,
        Err(reason) => return refuse(&mut visitor, &reason),
    };
    let mut server = UnixStream::connect(searxng.socket())?;
    server.set_read_timeout(Some(PATIENCE))?;
    server.set_write_timeout(Some(PATIENCE))?;
    server.write_all(&first[..length])?;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = io::copy(&mut &visitor, &mut &server);
        });
        // SearXNG closes the connection after each answer.
        let passed = io::copy(&mut &server, &mut &visitor);
        let _ = visitor.shutdown(Shutdown::Both);
        let _ = server.shutdown(Shutdown::Both);
        passed.map(drop)
    })
}

fn refuse(visitor: &mut TcpStream, reason: &str) -> io::Result<()> {
    let text = format!("Riggy cannot search: {reason}.\n");
    write!(
        visitor,
        "HTTP/1.1 503 Service Unavailable\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
        text.len()
    )
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::super::tests::searxng;
    use super::*;

    /// What the page at this port answers.
    fn answer(port: u16) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        write!(stream, "GET /?q=riggy&engines=none HTTP/1.0\r\n\r\n").unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    }

    /// A port that nobody uses.
    fn free_port() -> u16 {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.local_addr().unwrap().port()
    }

    /// Opens the page, like Riggy with several tries: a program that another test starts may hold the port for a moment.
    fn open(page: &SearchPage, port: u16) {
        let until = Instant::now() + Duration::from_secs(10);
        while page.keep(Some(port)) != PageState::Open {
            assert!(Instant::now() < until, "it does not open");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_browser_reaches_searxng_and_starts_it() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("Without Python this is not tested.");
            return;
        }
        let searxng = Arc::new(searxng("page", Some("exec python3 \"${0%/*}/fake.py\"")));
        let page = SearchPage::new(searxng.clone());
        let port = free_port();
        open(&page, port);
        assert_eq!(page.keep(Some(port)), PageState::Open);
        // A connection without a request starts nothing.
        drop(TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap());
        assert!(searxng.running.lock().unwrap().is_none());
        assert!(answer(port).contains("\"title\": \"riggy\""));
        assert!(searxng.running.lock().unwrap().is_some());
        assert_eq!(page.keep(None), PageState::Closed);
        // The thread that waits for visitors needs a moment.
        let until = Instant::now() + Duration::from_secs(10);
        while TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {
            assert!(Instant::now() < until, "it stays open");
            std::thread::sleep(Duration::from_millis(20));
        }
        *searxng.running.lock().unwrap() = None;
        std::fs::remove_dir_all(&searxng.folder).unwrap();
    }

    #[test]
    fn a_taken_port_is_tried_again_and_a_missing_program_named() {
        let searxng = Arc::new(searxng("page-without", None));
        let page = SearchPage::new(searxng.clone());
        let other = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = other.local_addr().unwrap().port();
        assert!(matches!(page.keep(Some(port)), PageState::Blocked(_)));
        drop(other);
        open(&page, port);
        let answer = answer(port);
        assert!(answer.starts_with("HTTP/1.1 503"));
        assert!(answer.contains("can download it"));
        std::fs::remove_dir_all(&searxng.folder).unwrap();
    }
}
