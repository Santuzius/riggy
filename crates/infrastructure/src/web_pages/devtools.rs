//! The [DevTools protocol](https://chromedevtools.github.io/devtools-protocol), with which a program drives a browser: commands with replies, and events.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::WebSocket;
use tungstenite::protocol::Role;

/// The reply to a command, or why there is none.
type Reply = Result<Value, String>;

/// Something that has happened in a browser.
#[derive(Debug)]
pub(crate) struct Event {
    /// The session in which it happened.
    pub session: String,
    pub method: String,
    pub parameters: Value,
}

/// Hands a message to the browser.
type Input = Box<dyn FnMut(&str) -> io::Result<()> + Send>;

/// The connection to one browser. Several threads can use it at once.
pub(crate) struct DevTools {
    input: Mutex<Input>,
    state: Arc<Mutex<State>>,
    next: AtomicU64,
    /// Ends the connection to a browser that runs on.
    closing: Option<TcpStream>,
}

impl Drop for DevTools {
    fn drop(&mut self) {
        if let Some(stream) = &self.closing {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

#[derive(Default)]
struct State {
    /// The commands without a reply so far.
    open: HashMap<u64, Sender<Reply>>,
    /// Who hears of the events of which session.
    listeners: HashMap<String, Sender<Event>>,
    closed: bool,
}

/// How long a browser may take to accept a connection.
const GREETING: Duration = Duration::from_secs(10);
/// How long a command without a reply lets other things wait.
const MEANWHILE: Duration = Duration::from_millis(40);
const CLOSED: &str = "the browser has ended";

impl DevTools {
    /// Over the two pipes of a browser with `--remote-debugging-pipe`, where each message ends with a zero. Nobody else can reach such a browser, unlike one with a port.
    pub fn over_pipes(
        mut input: impl Write + Send + 'static,
        output: impl Read + Send + 'static,
    ) -> Self {
        let state = Arc::<Mutex<State>>::default();
        let reader = state.clone();
        std::thread::spawn(move || {
            let mut output = BufReader::new(output);
            let mut message = Vec::new();
            while output
                .read_until(0, &mut message)
                .is_ok_and(|size| size > 0)
            {
                message.pop();
                if let Ok(message) = serde_json::from_slice(&message) {
                    reader.lock().unwrap().take(message);
                }
                message.clear();
            }
            reader.lock().unwrap().close();
        });
        Self::new(state, move |message| {
            input.write_all(message.as_bytes())?;
            input.write_all(&[0])?;
            input.flush()
        })
    }

    /// Over the port of a browser that runs already, at an address such as `ws://127.0.0.1:9333/devtools/browser/1234`.
    pub fn over_socket(address: &str) -> Result<Self, String> {
        let fault = |err: io::Error| err.to_string();
        let host = address.trim_start_matches("ws://").split('/').next();
        let stream = TcpStream::connect(host.unwrap_or_default()).map_err(fault)?;
        let (input, closing) = (
            stream.try_clone().map_err(fault)?,
            stream.try_clone().map_err(fault)?,
        );
        stream.set_read_timeout(Some(GREETING)).map_err(fault)?;
        let (mut output, _) =
            tungstenite::client(address, stream).map_err(|err| err.to_string())?;
        output.get_ref().set_read_timeout(None).map_err(fault)?;
        // One end for each direction, so that nobody who sends has to wait until something comes.
        let mut input = WebSocket::from_raw_socket(input, Role::Client, None);
        let state = Arc::<Mutex<State>>::default();
        let reader = state.clone();
        std::thread::spawn(move || {
            while let Ok(message) = output.read() {
                if let Ok(message) = serde_json::from_slice(&message.into_data()) {
                    reader.lock().unwrap().take(message);
                }
            }
            reader.lock().unwrap().close();
        });
        let mut devtools = Self::new(state, move |message| {
            input.send(message.into()).map_err(io::Error::other)
        });
        devtools.closing = Some(closing);
        Ok(devtools)
    }

    fn new(
        state: Arc<Mutex<State>>,
        input: impl FnMut(&str) -> io::Result<()> + Send + 'static,
    ) -> Self {
        Self {
            input: Mutex::new(Box::new(input)),
            state,
            next: AtomicU64::new(1),
            closing: None,
        }
    }

    pub fn is_closed(&self) -> bool {
        self.state.lock().unwrap().closed
    }

    /// Runs a command, in a session or, without one, for the whole browser.
    pub fn call(
        &self,
        session: Option<&str>,
        method: &str,
        parameters: Value,
        patience: Duration,
    ) -> Reply {
        self.call_while(session, method, parameters, patience, || {})
    }

    /// The same, with something to do every now and then until the reply comes. Some commands only end after another one, such as a click that makes the page ask something.
    pub fn call_while(
        &self,
        session: Option<&str>,
        method: &str,
        parameters: Value,
        patience: Duration,
        mut meanwhile: impl FnMut(),
    ) -> Reply {
        let until = Instant::now() + patience;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let mut request = json!({ "id": id, "method": method, "params": parameters });
        if let Some(session) = session {
            request["sessionId"] = session.into();
        }
        let (sender, reply) = mpsc::channel();
        {
            let mut state = self.state.lock().unwrap();
            if state.closed {
                return Err(CLOSED.into());
            }
            state.open.insert(id, sender);
        }
        let sent = (self.input.lock().unwrap())(&request.to_string());
        let reply = match sent {
            Ok(()) => loop {
                let left = until.saturating_duration_since(Instant::now());
                match reply.recv_timeout(left.min(MEANWHILE)) {
                    Err(RecvTimeoutError::Timeout) if !left.is_zero() => meanwhile(),
                    other => break other,
                }
            },
            Err(_) => Err(RecvTimeoutError::Disconnected),
        };
        reply.unwrap_or_else(|reason| {
            self.state.lock().unwrap().open.remove(&id);
            Err(match reason {
                RecvTimeoutError::Timeout => format!("the browser does not answer ({method})"),
                RecvTimeoutError::Disconnected => CLOSED.into(),
            })
        })
    }

    /// Hands the events of a session to `listener`, and those of all sessions that come out of it.
    pub fn listen(&self, session: &str, listener: Sender<Event>) {
        let mut state = self.state.lock().unwrap();
        state.listeners.insert(session.into(), listener);
    }

    pub fn forget(&self, sessions: &[String]) {
        let mut state = self.state.lock().unwrap();
        for session in sessions {
            state.listeners.remove(session);
        }
    }
}

impl State {
    fn take(&mut self, mut message: Value) {
        if let Some(id) = message["id"].as_u64() {
            let reply = match message["error"]["message"].as_str() {
                Some(reason) => Err(reason.to_owned()),
                None => Ok(message["result"].take()),
            };
            if let Some(waiting) = self.open.remove(&id) {
                let _ = waiting.send(reply);
            }
            return;
        }
        let (Some(session), Some(method)) =
            (message["sessionId"].as_str(), message["method"].as_str())
        else {
            return;
        };
        let (session, method) = (session.to_owned(), method.to_owned());
        let parameters = message["params"].take();
        let Some(listener) = self.listeners.get(&session).cloned() else {
            return;
        };
        // At once, so that no event of the new session gets lost.
        if method == "Target.attachedToTarget"
            && let Some(new) = parameters["sessionId"].as_str()
        {
            self.listeners.insert(new.into(), listener.clone());
        }
        let _ = listener.send(Event {
            session,
            method,
            parameters,
        });
    }

    /// Nobody waits any longer, since their senders are gone.
    fn close(&mut self) {
        self.closed = true;
        self.open.clear();
        self.listeners.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(5);

    /// A connection, and the browser's ends of it.
    fn connection() -> (DevTools, BufReader<io::PipeReader>, io::PipeWriter) {
        let (commands, input) = io::pipe().unwrap();
        let (output, replies) = io::pipe().unwrap();
        (
            DevTools::over_pipes(input, output),
            BufReader::new(commands),
            replies,
        )
    }

    fn message(commands: &mut impl BufRead) -> Value {
        let mut message = Vec::new();
        commands.read_until(0, &mut message).unwrap();
        message.pop();
        serde_json::from_slice(&message).unwrap()
    }

    #[test]
    fn replies_reach_whoever_has_asked_even_in_another_order() {
        let (devtools, mut commands, mut replies) = connection();
        thread::scope(|scope| {
            let call = |method| devtools.call(Some("s"), method, json!({}), PATIENCE);
            let first = scope.spawn(move || call("first"));
            let one = message(&mut commands);
            let second = scope.spawn(move || call("second"));
            let two = message(&mut commands);
            assert_eq!(one["sessionId"], "s");
            let failure = json!({"id": two["id"], "error": {"message": "no"}});
            write!(replies, "{failure}\0").unwrap();
            let success = json!({"id": one["id"], "result": {"a": 1}});
            write!(replies, "{success}\0").unwrap();
            assert_eq!(first.join().unwrap(), Ok(json!({"a": 1})));
            assert_eq!(second.join().unwrap(), Err("no".into()));
        });
    }

    #[test]
    fn a_browser_that_ends_lets_nobody_wait() {
        let (devtools, _commands, replies) = connection();
        thread::scope(|scope| {
            let call = scope.spawn(|| devtools.call(None, "a", json!({}), PATIENCE));
            drop(replies);
            assert_eq!(call.join().unwrap(), Err(CLOSED.into()));
        });
        assert!(devtools.is_closed());
        assert!(devtools.call(None, "b", json!({}), PATIENCE).is_err());
    }

    #[test]
    fn a_silent_browser_is_not_waited_for_without_end() {
        let (devtools, _commands, _replies) = connection();
        let reply = devtools.call(None, "a", json!({}), Duration::from_millis(20));
        assert!(reply.unwrap_err().contains("does not answer"));
    }

    #[test]
    fn a_browser_that_runs_already_is_reached_over_its_port() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("ws://{}/devtools/browser/1", listener.local_addr().unwrap());
        let browser = thread::spawn(move || {
            let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            let request: Value =
                serde_json::from_slice(&socket.read().unwrap().into_data()).unwrap();
            let reply = json!({"id": request["id"], "result": request["method"]});
            socket.send(reply.to_string().into()).unwrap();
            // Until the other side is gone.
            socket.read().is_err()
        });
        let devtools = DevTools::over_socket(&address).unwrap();
        let reply = devtools.call(None, "a", json!({}), PATIENCE);
        assert_eq!(reply, Ok(json!("a")));
        drop(devtools);
        assert!(browser.join().unwrap());
        assert!(DevTools::over_socket("ws://127.0.0.1:1/a").is_err());
    }

    #[test]
    fn events_of_sessions_within_a_session_are_heard_too() {
        let (devtools, _commands, mut replies) = connection();
        let (sender, events) = mpsc::channel();
        devtools.listen("page", sender);
        for event in [
            json!({"sessionId": "other", "method": "x", "params": {}}),
            json!({"sessionId": "page", "method": "Target.attachedToTarget", "params": {"sessionId": "frame"}}),
            json!({"sessionId": "frame", "method": "y", "params": {"a": 1}}),
        ] {
            write!(replies, "{event}\0").unwrap();
        }
        let attached = events.recv_timeout(PATIENCE).unwrap();
        assert_eq!(attached.session, "page");
        let event = events.recv_timeout(PATIENCE).unwrap();
        assert_eq!((&*event.session, &*event.method), ("frame", "y"));
        assert_eq!(event.parameters["a"], 1);
    }
}
