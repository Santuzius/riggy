//! The program that an agent starts as its MCP server. It only passes lines on between the agent and the core, where the server itself runs. When Riggy is restarted, for example after an update, it connects again, and the agent notices nothing.

use std::collections::HashMap;
use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};
use std::thread::Scope;

use riggy_domain::messages::{Event, McpServer};
use riggy_domain::ports::{LinkClosed, Pipes};
use serde_json::{Value, json};

use super::{INTERNAL_ERROR, VERSION, failed, text};

const QUIT: &str = "Riggy has quit";

/// Connects to the server in the core.
pub type Connect<'a> = dyn Fn() -> Result<Pipes, LinkClosed> + 'a;

/// Passes the messages of the agent in `input` on, and the answers to `output`, until the input ends and everything is answered.
pub fn relay(
    server: McpServer,
    connect: &Connect,
    input: impl BufRead,
    output: impl Write + Send,
) -> io::Result<()> {
    let agent = AgentsEnd {
        server,
        output: Mutex::new(output),
    };
    std::thread::scope(|scope| {
        let mut relay = Relay {
            connect,
            agent: &agent,
            line: None,
            greeting: None,
        };
        for line in input.lines() {
            relay.pass_on(scope, &line?);
        }
        Ok(())
    })
}

struct Relay<'a, W> {
    connect: &'a Connect<'a>,
    agent: &'a AgentsEnd<W>,
    line: Option<Line>,
    /// How the agent has introduced itself, for a core that was started after that.
    greeting: Option<String>,
}

/// A connection to the core.
struct Line {
    input: Box<dyn Write + Send>,
    open: Arc<Mutex<Open>>,
}

/// The requests the core has not answered yet, by their number, or why it has gone.
type Open = Result<HashMap<String, Asked>, String>;

enum Asked {
    /// By the agent, with this message.
    Agent(Value),
    /// By the relay itself, so the agent does not expect the answer.
    Relay,
}

impl<'a, W: Write + Send> Relay<'a, W> {
    fn pass_on<'scope>(&mut self, scope: &'scope Scope<'scope, '_>, line: &str)
    where
        'a: 'scope,
        W: 'scope,
    {
        let Ok(message) = serde_json::from_str::<Value>(line) else {
            return;
        };
        let is_greeting = message["method"] == "initialize";
        if is_greeting {
            self.greeting = Some(line.into());
        }
        let is_there = self.line.as_ref().is_some_and(Line::is_open);
        if !is_there {
            self.line = None;
            match (self.connect)() {
                Ok(pipes) => self.connected(scope, pipes, is_greeting),
                Err(LinkClosed(reason)) => return self.agent.refuse(&message, &reason),
            }
        }
        let Some(connection) = &mut self.line else {
            return;
        };
        if let Err((message, reason)) = connection.send(line, message) {
            self.agent.refuse(&message, &reason);
        }
    }

    /// Listens to the core from now on, and introduces the agent to it unless it does so itself now.
    fn connected<'scope>(
        &mut self,
        scope: &'scope Scope<'scope, '_>,
        pipes: Pipes,
        is_greeting: bool,
    ) where
        'a: 'scope,
        W: 'scope,
    {
        let open = Arc::new(Mutex::new(Ok(HashMap::new())));
        let mut line = Line {
            input: pipes.input,
            open: open.clone(),
        };
        let (agent, answers) = (self.agent, pipes.output);
        scope.spawn(move || agent.listen(answers, &open));
        if let Some(greeting) = self.greeting.as_ref().filter(|_| !is_greeting) {
            line.repeat(greeting);
        }
        self.line = Some(line);
    }
}

impl Line {
    fn is_open(&self) -> bool {
        self.open.lock().unwrap().is_ok()
    }

    /// Hands the message back with the reason if the core has gone and nobody has told the agent.
    fn send(&mut self, line: &str, message: Value) -> Result<(), (Value, String)> {
        let id = request_id(&message);
        match (&mut *self.open.lock().unwrap(), &id) {
            (Ok(open), Some(id)) => drop(open.insert(id.clone(), Asked::Agent(message))),
            (Ok(_), None) => {}
            (Err(reason), _) => return Err((message, reason.clone())),
        }
        if self.write(line).is_err()
            && let Some(id) = id
            && let Ok(open) = &mut *self.open.lock().unwrap()
            && let Some(Asked::Agent(message)) = open.remove(&id)
        {
            return Err((message, QUIT.into()));
        }
        Ok(())
    }

    /// Introduces the agent once more. If the core has gone again, the next message will tell.
    fn repeat(&mut self, greeting: &str) {
        let id = serde_json::from_str(greeting)
            .ok()
            .as_ref()
            .and_then(request_id);
        if let (Ok(open), Some(id)) = (&mut *self.open.lock().unwrap(), id) {
            open.insert(id, Asked::Relay);
        }
        let _ = self.write(greeting);
    }

    fn write(&mut self, line: &str) -> io::Result<()> {
        self.input.write_all(format!("{line}\n").as_bytes())?;
        self.input.flush()
    }
}

/// The number of a request; none for messages that need no answer.
fn request_id(message: &Value) -> Option<String> {
    let id = message.get("id")?;
    message.get("method").map(|_| id.to_string())
}

/// The agent, as the relay sees it.
struct AgentsEnd<W> {
    server: McpServer,
    output: Mutex<W>,
}

impl<W: Write> AgentsEnd<W> {
    /// Passes on what the core says until it has gone, and answers then what it has left open.
    fn listen(&self, answers: impl BufRead, open: &Mutex<Open>) {
        let mut reason = QUIT.to_owned();
        for line in answers.lines().map_while(Result::ok) {
            if let Ok(Event::Refused(why)) = serde_json::from_str(&line) {
                reason = why;
                continue;
            }
            let message: Value = serde_json::from_str(&line).unwrap_or_default();
            let asked = message.get("id").and_then(|id| {
                let mut open = open.lock().unwrap();
                open.as_mut().ok()?.remove(&id.to_string())
            });
            if matches!(asked, Some(Asked::Relay)) {
                // This Riggy may be a newer one with other tools.
                let changed =
                    json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" });
                self.write(&changed.to_string());
            } else {
                self.write(&line);
            }
        }
        let left = std::mem::replace(&mut *open.lock().unwrap(), Err(reason.clone()));
        for asked in left.into_iter().flatten() {
            if let (_, Asked::Agent(message)) = asked {
                self.refuse(&message, &reason);
            }
        }
    }

    /// Answers a request that the core does not get.
    fn refuse(&self, message: &Value, reason: &str) {
        let Some(id) = message.get("id").filter(|_| message["method"].is_string()) else {
            return;
        };
        let reply = if message["method"] == "tools/call" {
            let mut result = match self.server {
                // Failing to speak must never look like a failed turn.
                McpServer::Speaking => text(format!("Not delivered. {reason}.")),
                McpServer::Browsing | McpServer::Library | McpServer::Delegating => failed(
                    format!("{reason}. Its tools work again as soon as the user has started it."),
                ),
            };
            if message["params"]["_meta"][VERSION].is_string() {
                result["resultType"] = "complete".into();
            }
            json!({ "jsonrpc": "2.0", "id": id, "result": result })
        } else {
            json!({ "jsonrpc": "2.0", "id": id, "error": { "code": INTERNAL_ERROR, "message": reason } })
        };
        self.write(&reply.to_string());
    }

    /// If the agent has gone, its input ends too.
    fn write(&self, line: &str) {
        let mut output = self.output.lock().unwrap();
        let _ = output
            .write_all(format!("{line}\n").as_bytes())
            .and_then(|()| output.flush());
    }
}

#[cfg(test)]
mod tests {
    use std::io::BufReader;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::super::fakes::conversation;
    use super::*;

    /// A core that answers every request with its method, and quits instead of answering `quit`. It keeps what it hears.
    fn core(heard: &Arc<Mutex<Vec<String>>>) -> Pipes {
        let (requests, input) = io::pipe().unwrap();
        let (output, mut answers) = io::pipe().unwrap();
        let heard = heard.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(requests).lines().map_while(Result::ok) {
                let request: Value = serde_json::from_str(&line).unwrap();
                let method = request["method"].as_str().unwrap().to_owned();
                heard.lock().unwrap().push(method.clone());
                if method == "quit" {
                    return;
                }
                if let Some(id) = request.get("id") {
                    writeln!(answers, "{}", json!({ "id": id, "result": method })).unwrap();
                }
            }
        });
        Pipes {
            input: Box::new(input),
            output: Box::new(BufReader::new(output)),
        }
    }

    /// What the agent gets for `lines`.
    fn relayed(server: McpServer, connect: &Connect, lines: &[Value]) -> Vec<Value> {
        conversation(lines, true, |input, output| {
            relay(server, connect, input, output).unwrap();
        })
    }

    fn request(id: u32, method: &str) -> Value {
        json!({ "id": id, "method": method })
    }

    #[test]
    fn the_agent_goes_on_with_a_core_that_was_started_again() {
        let heard = Arc::default();
        let replies = relayed(
            McpServer::Browsing,
            &|| Ok(core(&heard)),
            &[
                request(0, "initialize"),
                json!({ "method": "notifications/initialized" }),
                request(1, "quit"),
                request(2, "tools/call"),
                request(3, "ping"),
            ],
        );
        assert_eq!(replies[0]["result"], "initialize");
        assert_eq!(replies[1]["error"]["message"], "Riggy has quit");
        assert_eq!(replies[2]["method"], "notifications/tools/list_changed");
        assert_eq!(replies[3], json!({ "id": 2, "result": "tools/call" }));
        assert_eq!(replies[4], json!({ "id": 3, "result": "ping" }));
        assert_eq!(replies.len(), 5);
        let heard = heard.lock().unwrap();
        let again = ["initialize", "tools/call", "ping"];
        assert_eq!(
            heard[..3],
            ["initialize", "notifications/initialized", "quit"]
        );
        assert_eq!(heard[3..], again);
    }

    #[test]
    fn without_a_core_the_agent_learns_why() {
        let tries = AtomicUsize::new(0);
        let connect = || {
            tries.fetch_add(1, Ordering::Relaxed);
            Err(LinkClosed("Riggy does not run".into()))
        };
        let lines = [
            request(0, "initialize"),
            json!({ "method": "notifications/initialized" }),
            request(1, "tools/call"),
        ];
        let replies = relayed(McpServer::Speaking, &connect, &lines);
        assert_eq!(replies[0]["error"]["message"], "Riggy does not run");
        let told = |replies: &[Value]| replies[1]["result"]["content"][0]["text"].clone();
        assert_eq!(told(&replies), "Not delivered. Riggy does not run.");
        assert!(replies[1]["result"]["isError"].is_null());
        assert_eq!(tries.load(Ordering::Relaxed), 3);

        let refusal = || {
            let refused = format!("{}\n", json!({ "refused": "Too old" }));
            Ok(Pipes {
                input: Box::new(io::sink()),
                output: Box::new(io::Cursor::new(refused)),
            })
        };
        let replies = relayed(McpServer::Browsing, &refusal, &lines);
        assert_eq!(replies[0]["error"]["message"], "Too old");
        assert!(told(&replies).as_str().unwrap().starts_with("Too old. "));
        assert_eq!(replies[1]["result"]["isError"], true);
    }
}
