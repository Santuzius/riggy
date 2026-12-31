//! The MCP server of another program, whose tools Riggy passes on. Here Riggy is the client.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::ports::{Pipes, ToolProgram};
use serde_json::{Value, json};

use super::{HANDSHAKE_VERSIONS, UNKNOWN_METHOD};

/// How long the program may take to start, also the first time, when it may have to load parts of itself from the net.
const START: Duration = Duration::from_secs(300);

/// Starts its program when its tools are needed, and again if it has ended.
pub struct PassedOn {
    program: Arc<dyn ToolProgram>,
    state: Mutex<State>,
    changed: Condvar,
}

enum State {
    Resting,
    Starting,
    Running(Arc<Running>),
    Failed(String),
    /// Nobody needs it any more, so it never starts again.
    Ended,
}

/// Why there are no tools at the moment.
pub enum Absence {
    StillStarting,
    Failed(String),
}

impl PassedOn {
    pub fn new(program: Arc<dyn ToolProgram>) -> Arc<Self> {
        Arc::new(Self {
            program,
            state: Mutex::new(State::Resting),
            changed: Condvar::new(),
        })
    }

    pub fn name(&self) -> &str {
        self.program.name()
    }

    /// The tools of the program, and whether that may not be the last word because it still starts. Those it had the last time count until then; if they are not known, it gets until `until`.
    pub fn tools(&self, until: Instant) -> (Vec<Value>, bool) {
        let absence = match self.running(Instant::now()) {
            Ok(running) => return (running.tools.clone(), false),
            Err(absence) => absence,
        };
        let is_starting = matches!(absence, Absence::StillStarting);
        if let Some(known) = self.program.known_tools() {
            return (known, is_starting);
        }
        match self.running(until) {
            Ok(running) => (running.tools.clone(), false),
            Err(Absence::StillStarting) => (Vec::new(), true),
            Err(Absence::Failed(_)) => (Vec::new(), false),
        }
    }

    /// Whether the program has this tool, as far as that is known.
    pub fn may_have(&self, tool: &str) -> bool {
        match self.running(Instant::now()) {
            Ok(running) => running.has(tool),
            Err(_) => self
                .program
                .known_tools()
                .is_none_or(|known| has(&known, tool)),
        }
    }

    /// Starts the program unless it runs or starts already. Returns at once.
    pub fn start(self: &Arc<Self>, agent: &str) {
        let mut state = self.state.lock().unwrap();
        let stays = match &*state {
            State::Starting | State::Ended => true,
            State::Running(running) => running.lives(),
            State::Resting | State::Failed(_) => false,
        };
        if stays {
            return;
        }
        *state = State::Starting;
        let (starting, agent) = (self.clone(), agent.to_owned());
        std::thread::spawn(move || {
            let started = starting
                .program
                .start()
                .and_then(|pipes| Running::greeted(pipes, &agent));
            if let Ok(running) = &started
                && starting.program.known_tools().as_ref() != Some(&running.tools)
            {
                starting.program.keep_tools(&running.tools);
            }
            let mut state = starting.state.lock().unwrap();
            if matches!(*state, State::Ended) {
                return;
            }
            *state = match started {
                Ok(running) => State::Running(Arc::new(running)),
                Err(reason) => {
                    eprintln!("riggy: {} does not start: {reason}", starting.name());
                    State::Failed(reason)
                }
            };
            drop(state);
            starting.changed.notify_all();
        });
    }

    /// Ends the program for good, also while calls still wait for it.
    pub fn end(&self) {
        let state = std::mem::replace(&mut *self.state.lock().unwrap(), State::Ended);
        self.changed.notify_all();
        if let State::Running(running) = state {
            running.end();
        }
    }

    /// The program once it runs, for at most this time.
    pub fn running(&self, until: Instant) -> Result<Arc<Running>, Absence> {
        let left = until.saturating_duration_since(Instant::now());
        let state = self.state.lock().unwrap();
        let (state, _) = self
            .changed
            .wait_timeout_while(state, left, |state| matches!(state, State::Starting))
            .unwrap();
        match &*state {
            State::Running(running) => Ok(running.clone()),
            State::Failed(reason) => Err(Absence::Failed(reason.clone())),
            State::Starting => Err(Absence::StillStarting),
            State::Resting => Err(Absence::Failed("It was never started".into())),
            State::Ended => Err(Absence::Failed("It has ended".into())),
        }
    }
}

/// A program that has introduced itself.
pub struct Running {
    /// As the program describes them.
    pub tools: Vec<Value>,
    link: Arc<Link>,
}

struct Link {
    input: Mutex<Box<dyn Write + Send>>,
    waiting: Mutex<Waiting>,
}

/// Who waits for the answer to which request.
struct Waiting {
    next: u64,
    answers: HashMap<u64, Sender<Value>>,
    /// The program has ended, so no answers come any more.
    ended: bool,
}

impl Running {
    fn greeted(pipes: Pipes, agent: &str) -> Result<Self, String> {
        let link = Arc::new(Link {
            input: Mutex::new(pipes.input),
            waiting: Mutex::new(Waiting {
                next: 1,
                answers: HashMap::new(),
                ended: false,
            }),
        });
        let (listening, output) = (link.clone(), pipes.output);
        std::thread::spawn(move || listening.listen(output));
        // The program tells the user which agent uses it.
        let info = json!({ "protocolVersion": HANDSHAKE_VERSIONS[0], "capabilities": {}, "clientInfo": { "name": agent, "title": agent, "version": env!("CARGO_PKG_VERSION") } });
        link.result("initialize", info, Some(START))?;
        link.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        let mut list = link.result("tools/list", json!({}), Some(START))?;
        let Value::Array(tools) = list["tools"].take() else {
            return Err("It names no tools".into());
        };
        Ok(Self { tools, link })
    }

    fn lives(&self) -> bool {
        !self.link.waiting.lock().unwrap().ended
    }

    pub fn has(&self, tool: &str) -> bool {
        has(&self.tools, tool)
    }

    /// The result as the program gives it, however long it takes: the agent has a limit of its own.
    pub fn call(&self, tool: &str, arguments: &Value) -> Result<Value, String> {
        self.call_within(None, tool, arguments)
    }

    pub fn call_within(
        &self,
        patience: Option<Duration>,
        tool: &str,
        arguments: &Value,
    ) -> Result<Value, String> {
        let mut params = json!({ "name": tool });
        if !arguments.is_null() {
            params["arguments"] = arguments.clone();
        }
        self.link.result("tools/call", params, patience)
    }

    /// The program ends when its input does.
    fn end(&self) {
        *self.link.input.lock().unwrap() = Box::new(std::io::sink());
    }
}

fn has(tools: &[Value], tool: &str) -> bool {
    tools.iter().any(|known| known["name"] == tool)
}

/// The listening thread holds the link too, so its input would stay open.
impl Drop for Running {
    fn drop(&mut self) {
        self.end();
    }
}

impl Link {
    fn send(&self, message: &Value) -> Result<(), String> {
        let mut input = self.input.lock().unwrap();
        writeln!(input, "{message}")
            .and_then(|()| input.flush())
            .map_err(|err| format!("It does not listen: {err}"))
    }

    fn result(
        &self,
        method: &str,
        params: Value,
        patience: Option<Duration>,
    ) -> Result<Value, String> {
        const ENDED: &str = "It has ended without an answer";
        let (sender, answer) = mpsc::channel();
        let id = {
            let mut waiting = self.waiting.lock().unwrap();
            if waiting.ended {
                return Err(ENDED.into());
            }
            let id = waiting.next;
            waiting.next += 1;
            waiting.answers.insert(id, sender);
            id
        };
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let reply = match patience {
            Some(patience) => answer.recv_timeout(patience),
            None => answer.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut reply = reply.map_err(|err| match err {
            RecvTimeoutError::Timeout => "It does not answer",
            RecvTimeoutError::Disconnected => ENDED,
        })?;
        match reply.get("error") {
            Some(error) => Err(error["message"].as_str().unwrap_or("Unknown error").into()),
            None => Ok(reply["result"].take()),
        }
    }

    /// Hands every answer to the one who waits for it, until the program ends.
    fn listen(&self, output: Box<dyn BufRead + Send>) {
        for line in output.lines().map_while(Result::ok) {
            // Some programs also print other things.
            let Ok(message) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let id = &message["id"];
            match message["method"].as_str() {
                None => {
                    let waiting = id
                        .as_u64()
                        .and_then(|id| self.waiting.lock().unwrap().answers.remove(&id));
                    if let Some(waiting) = waiting {
                        let _ = waiting.send(message);
                    }
                }
                Some(_) if id.is_null() => {}
                Some("ping") => {
                    let _ = self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": {} }));
                }
                Some(method) => {
                    let error = json!({ "code": UNKNOWN_METHOD, "message": format!("Unknown method: {method}") });
                    let _ = self.send(&json!({ "jsonrpc": "2.0", "id": id, "error": error }));
                }
            }
        }
        let mut waiting = self.waiting.lock().unwrap();
        waiting.ended = true;
        waiting.answers.clear();
    }
}
