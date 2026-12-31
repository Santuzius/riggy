//! The connection to the core over `riggy.sock`.

use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use riggy_domain::messages::{Client, Event, McpServer, PROTOCOL, Request};
use riggy_domain::ports::{CoreLink, LinkClosed, Pipes};

use crate::processes::ancestors::ancestors;

pub struct CoreSocket {
    stream: UnixStream,
    /// Filled by a thread, so that waiting for an event never takes longer than asked.
    events: Receiver<Event>,
}

impl CoreSocket {
    /// Connects to the core on the socket at `path` and introduces `client`.
    pub fn connected(path: &Path, client: Client) -> Result<Self, LinkClosed> {
        let stream = introduced(path, client)?;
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
        Ok(Self { stream, events })
    }
}

/// The connection of an agent to its MCP server in the core.
pub fn mcp_server(path: &Path, server: McpServer) -> Result<Pipes, LinkClosed> {
    let stream = introduced(path, Client::Agent(server))?;
    Ok(Pipes {
        output: Box::new(BufReader::new(stream.try_clone().map_err(closed)?)),
        input: Box::new(Input(stream)),
    })
}

/// What the agent says. When it is dropped, the core knows that the agent has gone, but can still finish its answers.
struct Input(UnixStream);

impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

impl Drop for Input {
    fn drop(&mut self) {
        let _ = self.0.shutdown(Shutdown::Write);
    }
}

/// A connection to the core on the socket at `path` that `client` has opened with a hello.
fn introduced(path: &Path, client: Client) -> Result<UnixStream, LinkClosed> {
    let mut stream = UnixStream::connect(path)
        .map_err(|err| LinkClosed(format!("Riggy does not run ({}: {err})", path.display())))?;
    let hello = Request::Hello {
        protocol: PROTOCOL,
        client,
        ancestors: ancestors(),
    };
    send(&mut stream, &hello)?;
    Ok(stream)
}

fn send(stream: &mut UnixStream, request: &Request) -> Result<(), LinkClosed> {
    let mut line = serde_json::to_string(request).map_err(closed)?;
    line.push('\n');
    stream.write_all(line.as_bytes()).map_err(closed)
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
        send(&mut self.stream, request)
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
