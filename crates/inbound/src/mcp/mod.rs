//! The MCP servers: [`speaking`] with the voice, [`browsing`] with everything around web pages, [`searching`] for finding them, [`library`] with the user's skills, [`delegating`] for work that agents hand to each other, [`desktop`] for programs with windows. They run in the core, once for each agent that is connected; the program that the agent starts only passes on what both say ([`relay`]).
//!
//! They serve both kinds of clients the [specification](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) knows: those that open with `initialize` (up to revision 2025-11-25) and those that send version and name with every request.

use std::io::{self, BufRead, Write};
use std::sync::{Condvar, Mutex};
use std::thread::Scope;

use riggy_domain::agent::{AgentId, Caller};
use riggy_domain::language::Language;
use riggy_domain::ports::AgentEvents;
use riggy_domain::settings::Settings;
use riggy_domain::skills::shortened;
use serde_json::{Value, json};

use calls::Calls;

pub mod browsing;
mod calls;
mod commands;
pub mod delegating;
pub mod desktop;
pub mod library;
mod passing;
mod reading;
pub mod relay;
pub mod searching;
pub mod speaking;
mod tabs;
mod using;

/// The revision without a handshake.
const MODERN_VERSION: &str = "2026-07-28";
/// The revisions with a handshake, the newest first.
const HANDSHAKE_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
const UNKNOWN_METHOD: i64 = -32601;
const UNSUPPORTED_VERSION: i64 = -32022;
const INTERNAL_ERROR: i64 = -32603;
const INSTRUCTIONS_LIMIT: usize = 4096;
/// Where a request without a handshake names its revision.
const VERSION: &str = "io.modelcontextprotocol/protocolVersion";

/// The settings at this moment: the user may change them while the agent runs.
pub type Present<'a> = dyn Fn() -> Settings + Sync + 'a;

/// Tells the server of one agent that the settings have changed.
#[derive(Default)]
pub struct Changes {
    state: Mutex<News>,
    told: Condvar,
}

#[derive(Default)]
struct News {
    is_new: bool,
    /// The agent is gone, so nobody waits any more.
    is_over: bool,
}

impl Changes {
    pub fn tell(&self) {
        self.state.lock().unwrap().is_new = true;
        self.told.notify_all();
    }

    fn end(&self) {
        self.state.lock().unwrap().is_over = true;
        self.told.notify_all();
    }

    /// Waits for the next change; false once the agent is gone.
    fn next(&self) -> bool {
        let state = self.state.lock().unwrap();
        let mut state = self
            .told
            .wait_while(state, |news| !news.is_new && !news.is_over)
            .unwrap();
        state.is_new = false;
        !state.is_over
    }
}

/// The agent that a server works for.
pub struct Agent<'a> {
    events: &'a dyn AgentEvents,
    caller: Mutex<Caller>,
}

impl<'a> Agent<'a> {
    /// `ancestors` are the process numbers of the programs that started its end of the connection.
    pub fn new(events: &'a dyn AgentEvents, id: AgentId, ancestors: Vec<u32>) -> Self {
        let caller = Mutex::new(Caller {
            id,
            name: "Agent".into(),
            ancestors,
        });
        Self { events, caller }
    }

    fn meet(&self, name: &str) {
        self.caller.lock().unwrap().name = name.into();
    }

    fn caller(&self) -> Caller {
        self.caller.lock().unwrap().clone()
    }

    fn leave(&self) {
        let id = self.caller.lock().unwrap().id;
        self.events.left(id);
    }
}

/// What one server offers.
pub trait Tools: Sync {
    const NAME: &'static str;
    const TITLE: &'static str;
    /// Whether a request may be answered while an earlier one still waits.
    const SIDE_BY_SIDE: bool;

    /// The agent says who it is, with its name as people write it.
    fn meet(&self, agent: &str);
    /// The name of the conversation that the next call comes from, if the agent's program tells it.
    fn is_in(&self, _thread: &str) {}
    /// What the agent is told to do.
    fn instructions(&self) -> Option<String>;
    /// The tools there are now, and whether more may come.
    fn tools(&self) -> (Vec<Value>, bool);
    /// Returns once no more tools come, and whether they are other ones than those the agent was `told`.
    fn all_there(&self, _told: &[Value]) -> bool {
        false
    }
    /// The result of a call; none if there is no such tool.
    fn call(&self, tool: &str, arguments: &Value) -> Option<Value>;
    /// Follows the settings after a change. Returns whether the tools are other ones now.
    fn adapt(&self) -> bool;
    /// What there is to do beside the calls. Returns after [`Tools::leave`].
    fn look_after(&self) {}
    /// The agent is gone, though some of its calls may still run.
    fn leave(&self);
}

struct Failure {
    code: i64,
    message: String,
    data: Value,
}

/// Answers the requests in `input` until it ends, and the agent has gone with it.
pub fn serve<T: Tools>(
    tools: &T,
    changes: &Changes,
    input: impl BufRead,
    output: impl Write + Send,
) -> io::Result<()> {
    let conversation = Conversation {
        tools,
        calls: Calls::default(),
        output: Mutex::new(output),
    };
    std::thread::scope(|scope| {
        scope.spawn(|| tools.look_after());
        scope.spawn(|| {
            while changes.next() {
                // If the agent is gone, the input ends too.
                if tools.adapt() {
                    let _ = conversation.tell_of_tools();
                }
            }
        });
        let _leaving = Leaving(tools, changes);
        let conversation = &conversation;
        for line in input.lines() {
            let Ok(mut message) = serde_json::from_str::<Value>(&line?) else {
                continue;
            };
            // Notifications carry no id and get no reply.
            let (Some(id), Some(method)) = (
                message.get("id").cloned(),
                message["method"].as_str().map(str::to_owned),
            ) else {
                continue;
            };
            let params = message["params"].take();
            let slow = matches!(method.as_str(), "tools/list" | "tools/call");
            if T::SIDE_BY_SIDE && slow {
                // If the agent is gone, the input ends too.
                scope.spawn(move || conversation.answer(scope, &id, &method, &params));
            } else {
                conversation.answer(scope, &id, &method, &params)?;
            }
        }
        Ok(())
    })
}

/// Says that the agent is gone, whatever has ended the conversation.
struct Leaving<'a, T: Tools>(&'a T, &'a Changes);

impl<T: Tools> Drop for Leaving<'_, T> {
    fn drop(&mut self) {
        self.1.end();
        self.0.leave();
    }
}

/// What the server says to one agent.
struct Conversation<'a, T, W> {
    tools: &'a T,
    calls: Calls,
    output: Mutex<W>,
}

impl<'a, T: Tools, W: Write + Send> Conversation<'a, T, W> {
    fn send(&self, message: &Value) -> io::Result<()> {
        // In one piece, since each write to a socket costs time.
        let line = format!("{message}\n");
        let mut output = self.output.lock().unwrap();
        output.write_all(line.as_bytes())?;
        output.flush()
    }

    fn tell_of_tools(&self) -> io::Result<()> {
        self.send(&json!({ "jsonrpc": "2.0", "method": "notifications/tools/list_changed" }))
    }

    fn answer<'scope>(
        &self,
        scope: &'scope Scope<'scope, '_>,
        id: &Value,
        method: &str,
        params: &Value,
    ) -> io::Result<()>
    where
        'a: 'scope,
    {
        let mut more_come = false;
        match self.result(scope, method, params, &mut more_come) {
            Ok(result) => {
                self.send(&json!({ "jsonrpc": "2.0", "id": id, "result": result }))?;
                let told = result["tools"].as_array().filter(|_| more_come);
                if told.is_some_and(|told| self.tools.all_there(told)) {
                    self.tell_of_tools()?;
                }
                Ok(())
            }
            Err(Failure {
                code,
                message,
                data,
            }) => self.send(
                &json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message, "data": data } }),
            ),
        }
    }

    /// The result of a request. `more_come` becomes true if it is a list of tools that may not be the last word.
    fn result<'scope>(
        &self,
        scope: &'scope Scope<'scope, '_>,
        method: &str,
        params: &Value,
        more_come: &mut bool,
    ) -> Result<Value, Failure>
    where
        'a: 'scope,
    {
        let tools = self.tools;
        let version = params["_meta"][VERSION].as_str();
        if let Some(version) = version
            && version != MODERN_VERSION
        {
            let data = json!({ "supported": [MODERN_VERSION], "requested": version });
            return Err(Failure {
                code: UNSUPPORTED_VERSION,
                message: "Unsupported protocol version".into(),
                data,
            });
        }
        for client in [
            &params["_meta"]["io.modelcontextprotocol/clientInfo"],
            &params["clientInfo"],
        ] {
            if let Some(name) = client["title"].as_str().or(client["name"].as_str()) {
                tools.meet(&agent_name(name));
            }
        }
        let mut result = match method {
            "initialize" => handshake::<T>(params["protocolVersion"].as_str().unwrap_or_default()),
            "server/discover" => discovery::<T>(),
            "ping" => json!({}),
            "tools/list" => {
                let (list, incomplete) = tools.tools();
                *more_come = incomplete;
                json!({ "tools": list })
            }
            "tools/call" => {
                let tool = params["name"].as_str().unwrap_or_default();
                let arguments = &params["arguments"];
                // Codex names it, as its commands at the end of a turn do.
                if let Some(thread) = params["_meta"]["threadId"].as_str() {
                    tools.is_in(thread);
                }
                let result = if T::SIDE_BY_SIDE {
                    let call = (tool.to_owned(), arguments.clone());
                    self.calls
                        .result(scope, tool, arguments, move || tools.call(&call.0, &call.1))
                } else {
                    tools.call(tool, arguments)
                };
                result.ok_or_else(|| unknown(format!("Unknown tool: {tool}")))?
            }
            _ => return Err(unknown(format!("Unknown method: {method}"))),
        };
        if matches!(method, "initialize" | "server/discover")
            && let Some(text) = tools.instructions()
        {
            result["instructions"] = shortened(&text, INSTRUCTIONS_LIMIT).into();
        }
        if version.is_some() {
            result["resultType"] = "complete".into();
            if matches!(method, "server/discover" | "tools/list") {
                // The settings may change while the agent runs, so nothing is kept.
                result["ttlMs"] = 0.into();
                result["cacheScope"] = "private".into();
            }
        }
        Ok(result)
    }
}

fn unknown(message: String) -> Failure {
    Failure {
        code: UNKNOWN_METHOD,
        message,
        data: Value::Null,
    }
}

fn server_info<T: Tools>() -> Value {
    json!({ "name": T::NAME, "title": T::TITLE, "version": env!("CARGO_PKG_VERSION") })
}

/// The user may switch the server on or off at any time.
fn capabilities() -> Value {
    json!({ "tools": { "listChanged": true } })
}

/// The reply to `initialize`, in the version the client asks for or the newest one with a handshake.
fn handshake<T: Tools>(asked: &str) -> Value {
    let version = HANDSHAKE_VERSIONS
        .into_iter()
        .find(|v| *v == asked)
        .unwrap_or(HANDSHAKE_VERSIONS[0]);
    json!({ "protocolVersion": version, "capabilities": capabilities(), "serverInfo": server_info::<T>() })
}

fn discovery<T: Tools>() -> Value {
    json!({ "supportedVersions": [MODERN_VERSION], "capabilities": capabilities(), "_meta": { "io.modelcontextprotocol/serverInfo": server_info::<T>() } })
}

/// The result of a call that is just a text.
fn text(text: impl Into<String>) -> Value {
    json!({ "content": [{ "type": "text", "text": text.into() }] })
}

/// The result of a call that has failed, so that the agent reads the reason.
fn failed(reason: impl Into<String>) -> Value {
    let mut result = text(reason);
    result["isError"] = true.into();
    result
}

/// What a call of a tool can change.
#[derive(Clone, Copy)]
enum Effect {
    /// Nothing, and it needs nothing from elsewhere.
    None,
    /// Nothing: it only reads pages.
    Nothing,
    /// Only what Riggy says and shows.
    Riggy,
    /// It opens web pages, but does nothing on them.
    Pages,
    /// Whatever can be done on a web page.
    Anything,
}

/// The [hints](https://modelcontextprotocol.io/specification/2025-11-25/schema#toolannotations) for agents that ask the user before a call or make several at once.
fn annotations(effect: Effect) -> Value {
    json!({
        "readOnlyHint": matches!(effect, Effect::None | Effect::Nothing),
        "destructiveHint": matches!(effect, Effect::Anything),
        "openWorldHint": !matches!(effect, Effect::None | Effect::Riggy),
    })
}

/// The language in the arguments of a tool, or what is wrong with it.
fn language(arguments: &Value, switched_on: &[Language]) -> Result<Language, String> {
    let language: Language = arguments["language"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|err| format!("Error: {err}."))?;
    if switched_on.contains(&language) {
        Ok(language)
    } else {
        Err(format!(
            "Error: {language} is not switched on in Riggy's settings, only {}.",
            codes(switched_on).join(", ")
        ))
    }
}

fn codes(languages: &[Language]) -> Vec<&'static str> {
    languages.iter().map(|language| language.code()).collect()
}

/// The name of an agent as people write it: "claude-code" becomes "Claude Code", "codex-mcp-client" becomes "Codex".
fn agent_name(name: &str) -> String {
    if name.eq_ignore_ascii_case("opencode") {
        return "OpenCode".into();
    }
    let words = name.split(['-', '_', ' ']).filter(|word| {
        !word.is_empty() && !["mcp", "client"].contains(&word.to_lowercase().as_str())
    });
    let words: Vec<String> = words
        .map(|word| {
            let mut letters = word.chars();
            letters
                .next()
                .map(|first| first.to_uppercase().chain(letters).collect())
                .unwrap_or_default()
        })
        .collect();
    if words.is_empty() {
        name.into()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod fakes {
    use std::io::{BufReader, PipeReader, PipeWriter};
    use std::time::Duration;

    use riggy_domain::agent::{AgentState, Message, Page, Said};
    use riggy_domain::messages::Answer;

    use super::*;

    /// As many characters of the instructions Codex 0.179 shows its model before the model has loaded a tool of the server.
    pub const SEEN_AT_FIRST: usize = 246;

    /// What the agent gets for `lines` from `serve`. Its input ends once all requests are answered; `one_by_one`, each line waits for the answers to the earlier ones.
    pub fn conversation(
        lines: &[Value],
        one_by_one: bool,
        serve: impl FnOnce(BufReader<PipeReader>, PipeWriter),
    ) -> Vec<Value> {
        let (input, mut requests) = io::pipe().unwrap();
        let (answers, output) = io::pipe().unwrap();
        std::thread::scope(|scope| {
            let agent = scope.spawn(move || {
                let mut answers = BufReader::new(answers).lines();
                let (mut replies, mut open) = (Vec::new(), 0);
                for (number, line) in lines.iter().enumerate() {
                    writeln!(requests, "{line}").unwrap();
                    open += usize::from(line.get("id").is_some());
                    while open > 0 && (one_by_one || number == lines.len() - 1) {
                        let reply = answers.next().unwrap().unwrap();
                        let reply: Value = serde_json::from_str(&reply).unwrap();
                        open -= usize::from(reply.get("id").is_some());
                        replies.push(reply);
                    }
                }
                replies
            });
            serve(BufReader::new(input), output);
            agent.join().unwrap()
        })
    }

    /// Delivers everything, shows every page but broken ones, and keeps what the agents say.
    #[derive(Default)]
    pub struct FakeEvents {
        /// With the names of the agents.
        pub spoken: Mutex<Vec<(String, Message)>>,
        pub left: Mutex<Vec<AgentId>>,
        pub helped: Mutex<Vec<(AgentState, String)>>,
    }

    impl AgentEvents for FakeEvents {
        fn spoke(&self, agent: &Caller, message: Message) -> Answer {
            let mut spoken = self.spoken.lock().unwrap();
            spoken.push((agent.name.clone(), message));
            Answer::Delivered
        }

        fn shows(&self, _: &Caller, page: Page) -> Result<Answer, String> {
            if page.url.contains("broken") {
                Err("no".into())
            } else {
                Ok(Answer::Delivered)
            }
        }

        fn last_said(&self, _: &Caller) -> Option<Said> {
            let helped = self.helped.lock().unwrap();
            helped.last().map(|(state, _)| Said {
                state: *state,
                ago: Duration::ZERO,
            })
        }

        fn helps(&self, _: &Caller, state: AgentState, text: String) {
            self.helped.lock().unwrap().push((state, text));
        }

        fn left(&self, agent: AgentId) {
            self.left.lock().unwrap().push(agent);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agents_get_readable_names() {
        assert_eq!(agent_name("claude-code"), "Claude Code");
        assert_eq!(agent_name("codex-mcp-client"), "Codex");
        assert_eq!(agent_name("opencode"), "OpenCode");
        assert_eq!(agent_name("antigravity-client"), "Antigravity");
        assert_eq!(agent_name("Zed"), "Zed");
        assert_eq!(agent_name("mcp"), "mcp");
        assert_eq!(agent_name("übersetzer"), "Übersetzer");
    }
}
