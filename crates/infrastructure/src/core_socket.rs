//! The connection to the core over `riggy.sock`.

use std::io::{BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use riggy_domain::messages::{Client, Event, PROTOCOL, Request};
use riggy_domain::ports::{CoreLink, LinkClosed};

use crate::processes::ancestors::ancestors;

pub struct CoreSocket {
    stream: UnixStream,
    /// Filled by a thread, so that waiting for an event never takes longer than asked.
    events: Receiver<Event>,
}

impl CoreSocket {
    /// Connects to the core on the socket at `path` and introduces `client`.
    pub fn connected(path: &Path, client: Client) -> Result<Self, LinkClosed> {
        let stream = UnixStream::connect(path)
            .map_err(|err| LinkClosed(format!("Riggy does not run ({}: {err})", path.display())))?;
        let reader = BufReader::new(stream.try_clone().map_err(closed)?);
        let (sender, events) = mpsc::channel();
        std::thread::spawn(move || {
            for line in reader.lines().map_while(Result::ok) {
                // An event this program does not know yet is skipped.
                if let Ok(event) = serde_json::from_str(&line)
                    && sender.send(event).is_err()
                {
                    break;
                }
            }
        });
        let mut link = Self { stream, events };
        link.send(&Request::Hello {
            protocol: PROTOCOL,
            client,
            ancestors: ancestors(),
        })?;
        Ok(link)
    }
}

/// Whether a core listens on the socket at `path`.
pub fn answers(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

fn closed(err: impl ToString) -> LinkClosed {
    LinkClosed(err.to_string())
}

impl CoreLink for CoreSocket {
    fn send(&mut self, request: &Request) -> Result<(), LinkClosed> {
        let mut line = serde_json::to_string(request).map_err(closed)?;
        line.push('\n');
        self.stream.write_all(line.as_bytes()).map_err(closed)
    }

    fn event(&mut self, wait: Duration) -> Result<Option<Event>, LinkClosed> {
        match self.events.recv_timeout(wait) {
            Ok(Event::Refused(reason)) => Err(LinkClosed(reason)),
            Ok(event) => Ok(Some(event)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(LinkClosed("Riggy has quit".into())),
        }
    }
}

/// Without this the reading thread would keep the connection open.
impl Drop for CoreSocket {
    fn drop(&mut self) {
        let _ = self.stream.shutdown(Shutdown::Both);
    }
}
