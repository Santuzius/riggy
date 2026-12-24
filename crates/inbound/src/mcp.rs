//! The MCP server of one agent, over stdin and stdout, with the tool `speak`. It passes everything on to the core.
//!
//! It serves both kinds of clients the [specification](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) knows: those that open with `initialize` (up to revision 2025-11-25) and those that send version and name with every request.

use std::io::{self, BufRead, Write};
use std::time::Duration;

use riggy_domain::agent::{AgentState, Message};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Client, Event, Request};
use riggy_domain::ports::{CoreLink, LinkClosed};
use riggy_domain::settings::{AgentSettings, Compacting, Settings};
use serde_json::{Value, json};

/// The revision without a handshake.
const MODERN_VERSION: &str = "2026-07-28";
/// The revisions with a handshake, the newest first.
const HANDSHAKE_VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];
/// When and how an agent speaks.
const SPEAKING: &str = include_str!("instructions.md");
const COMPACTING: &str = include_str!("compacting.md");
const THINKING: &str = include_str!("thinking.md");
const UNKNOWN_METHOD: i64 = -32601;
const UNSUPPORTED_VERSION: i64 = -32022;
/// How long the core may take for an answer.
const PATIENCE: Duration = Duration::from_secs(5);

/// Connects to the core as this client.
pub type Connect<'a> = dyn Fn(Client) -> Result<Box<dyn CoreLink>, LinkClosed> + 'a;

/// The settings at this moment: the user may change them while the agent runs.
pub type Present<'a> = dyn Fn() -> Settings + 'a;

pub struct McpServer<'a> {
    connect: &'a Connect<'a>,
    settings: &'a Present<'a>,
    /// Opened by the first text, because some agents start their servers twice and use only one.
    link: Option<Box<dyn CoreLink>>,
    agent: String,
}

struct Failure {
    code: i64,
    message: String,
    data: Value,
}

impl<'a> McpServer<'a> {
    pub fn new(connect: &'a Connect<'a>, settings: &'a Present<'a>) -> Self {
        Self {
            connect,
            settings,
            link: None,
            agent: "Agent".into(),
        }
    }

    /// Answers the requests in `input` until it ends.
    pub fn serve(&mut self, input: impl BufRead, mut output: impl Write) -> io::Result<()> {
        for line in input.lines() {
            let Ok(message) = serde_json::from_str::<Value>(&line?) else {
                continue;
            };
            // Notifications carry no id and get no reply.
            let (Some(id), Some(method)) = (message.get("id"), message["method"].as_str()) else {
                continue;
            };
            let reply = match self.result(method, &message["params"]) {
                Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                Err(Failure {
                    code,
                    message,
                    data,
                }) => {
                    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message, "data": data } })
                }
            };
            writeln!(output, "{reply}")?;
            output.flush()?;
        }
        Ok(())
    }

    fn result(&mut self, method: &str, params: &Value) -> Result<Value, Failure> {
        let version = params["_meta"]["io.modelcontextprotocol/protocolVersion"].as_str();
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
                self.agent = agent_name(name);
            }
        }
        let settings = (self.settings)();
        let languages = &settings.speech.languages;
        let mut result = match method {
            "initialize" => handshake(params["protocolVersion"].as_str().unwrap_or_default()),
            "server/discover" => discovery(),
            "ping" => json!({}),
            "tools/list" => json!({ "tools": [speak_tool(languages)] }),
            "tools/call" => match params["name"].as_str() {
                Some("speak") => {
                    json!({ "content": [{ "type": "text", "text": self.speak(&params["arguments"], languages) }] })
                }
                other => {
                    return Err(unknown(format!(
                        "Unknown tool: {}",
                        other.unwrap_or_default()
                    )));
                }
            },
            _ => return Err(unknown(format!("Unknown method: {method}"))),
        };
        if matches!(method, "initialize" | "server/discover")
            && let Some(text) = instructions(&settings.agents)
        {
            result["instructions"] = text.into();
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

    /// Hands a text to the core. Returns the status for the agent: failing to speak must never look like a failed turn.
    fn speak(&mut self, arguments: &Value, languages: &[Language]) -> String {
        let message = match message(arguments, languages) {
            Ok(message) => message,
            Err(reason) => return format!("{reason} Nothing was spoken."),
        };
        let mut answer = self.answer(&message);
        // The core may have been restarted since the last text.
        if answer.is_err() && self.link.take().is_some() {
            answer = self.answer(&message);
        }
        match answer {
            Ok(Answer::Speaking) => "Speaking.".into(),
            Ok(Answer::Silent(reason)) => format!("{reason} Nothing was spoken."),
            Err(LinkClosed(reason)) => {
                self.link = None;
                format!("{reason}. Nothing was spoken.")
            }
        }
    }

    fn answer(&mut self, message: &Message) -> Result<Answer, LinkClosed> {
        let link = match &mut self.link {
            Some(link) => link,
            none => none.insert((self.connect)(Client::Agent(self.agent.clone()))?),
        };
        link.send(&Request::Speak(message.clone()))?;
        loop {
            match link.event(PATIENCE)? {
                Some(Event::Answer(answer)) => return Ok(answer),
                Some(_) => {}
                None => return Err(LinkClosed("Riggy does not answer".into())),
            }
        }
    }
}

fn unknown(message: String) -> Failure {
    Failure {
        code: UNKNOWN_METHOD,
        message,
        data: Value::Null,
    }
}

fn server_info() -> Value {
    json!({ "name": "riggy", "title": "Riggy", "version": env!("CARGO_PKG_VERSION") })
}

/// The reply to `initialize`, in the version the client asks for or the newest one with a handshake.
fn handshake(asked: &str) -> Value {
    let version = HANDSHAKE_VERSIONS
        .into_iter()
        .find(|v| *v == asked)
        .unwrap_or(HANDSHAKE_VERSIONS[0]);
    json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": server_info() })
}

fn discovery() -> Value {
    json!({ "supportedVersions": [MODERN_VERSION], "capabilities": { "tools": {} }, "_meta": { "io.modelcontextprotocol/serverInfo": server_info() } })
}

fn speak_tool(languages: &[Language]) -> Value {
    json!({
        "name": "speak",
        "description": "Read a very short spoken summary of your message aloud on the user's speakers and show what you are doing. Returns immediately.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Plain text to speak." },
                "language": { "type": "string", "enum": codes(languages), "description": "Language of the text." },
                "state": { "type": "string", "enum": AgentState::ALL.map(AgentState::name), "description": "What you are doing now." },
            },
            "required": ["text", "language", "state"],
        },
    })
}

fn codes(languages: &[Language]) -> Vec<&'static str> {
    languages.iter().map(|language| language.code()).collect()
}

/// What the agent is told to do; none if everything is switched off.
fn instructions(agents: &AgentSettings) -> Option<String> {
    let parts = [
        (agents.instructions, SPEAKING),
        (agents.compacting == Compacting::Suggest, COMPACTING),
        (agents.suggest_thinking, THINKING),
    ];
    let wanted: Vec<&str> = parts
        .into_iter()
        .filter_map(|(on, text)| on.then_some(text))
        .collect();
    (!wanted.is_empty()).then(|| wanted.join("\n"))
}

/// The help of `riggy-mcp`. It always explains how to speak, since users who switch those instructions off may point their agent here.
pub fn help(agents: &AgentSettings) -> String {
    let shown = AgentSettings {
        instructions: true,
        ..agents.clone()
    };
    format!(
        "riggy-mcp: MCP server (stdio) with the tool `speak(text, language, state)`, which reads a short text aloud through Riggy and shows what the agent is doing.\n\nUsage: riggy-mcp [--help]\n\n# Instructions for the agent\n\n{}",
        instructions(&shown).unwrap_or_default()
    )
}

/// The message in the arguments of the tool, or what is wrong with them.
fn message(arguments: &Value, languages: &[Language]) -> Result<Message, String> {
    let text = arguments["text"].as_str().unwrap_or_default().trim();
    if text.is_empty() {
        return Err("The text is empty.".into());
    }
    let language: Language = arguments["language"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|err| format!("Error: {err}."))?;
    if !languages.contains(&language) {
        return Err(format!(
            "Error: {language} is not switched on in Riggy's settings, only {}.",
            codes(languages).join(", ")
        ));
    }
    let state = arguments["state"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|err| format!("Error: {err}."))?;
    Ok(Message {
        text: text.into(),
        language,
        state,
    })
}

/// The name of an agent as people write it: "claude-code" becomes "Claude Code", "codex-mcp-client" becomes "Codex".
fn agent_name(name: &str) -> String {
    let words = name.split(['-', '_', ' ']).filter(|word| {
        !word.is_empty() && !["mcp", "client"].contains(&word.to_lowercase().as_str())
    });
    let words: Vec<String> = words
        .map(|word| word[..1].to_uppercase() + &word[1..])
        .collect();
    if words.is_empty() {
        name.into()
    } else {
        words.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    /// A core that answers everything with "speaking" and keeps what it was sent.
    struct FakeLink(Arc<Mutex<Vec<Request>>>);

    impl CoreLink for FakeLink {
        fn send(&mut self, request: &Request) -> Result<(), LinkClosed> {
            self.0.lock().unwrap().push(request.clone());
            Ok(())
        }

        fn event(&mut self, _: Duration) -> Result<Option<Event>, LinkClosed> {
            Ok(Some(Event::Answer(Answer::Speaking)))
        }
    }

    /// The replies to `lines`, the clients that connected and what they sent.
    fn conversation(lines: &[Value]) -> (Vec<Value>, Vec<Client>, Vec<Request>) {
        let clients = Mutex::new(Vec::new());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let connect = |client: Client| {
            clients.lock().unwrap().push(client);
            Ok(Box::new(FakeLink(requests.clone())) as Box<dyn CoreLink>)
        };
        let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
        let mut output = Vec::new();
        McpServer::new(&connect, &Settings::default)
            .serve(input.as_bytes(), &mut output)
            .unwrap();
        let replies = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        let sent = requests.lock().unwrap().clone();
        (replies, clients.into_inner().unwrap(), sent)
    }

    fn call(id: u32, meta: Value) -> Value {
        json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "_meta": meta, "name": "speak", "arguments": { "text": "Done.", "language": "English", "state": "done" } } })
    }

    #[test]
    fn a_client_with_a_handshake_speaks() {
        let (replies, clients, sent) = conversation(&[
            json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code" } } }),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            call(1, json!({})),
            call(2, json!({})),
        ]);
        assert_eq!(replies.len(), 3);
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
        assert!(replies[0]["result"]["instructions"].is_string());
        assert_eq!(
            replies[1]["result"],
            json!({ "content": [{ "type": "text", "text": "Speaking." }] })
        );
        assert_eq!(clients, [Client::Agent("Claude Code".into())]);
        let message = Message {
            text: "Done.".into(),
            language: Language::English,
            state: AgentState::Done,
        };
        assert_eq!(
            sent,
            [Request::Speak(message.clone()), Request::Speak(message)]
        );
    }

    #[test]
    fn a_client_without_a_handshake_speaks() {
        let meta = |version: &str| json!({ "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientInfo": { "name": "x", "title": "Zed" } });
        let (replies, clients, _) = conversation(&[
            json!({ "jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": { "_meta": meta(MODERN_VERSION) } }),
            call(1, meta(MODERN_VERSION)),
            call(2, meta("1900-01-01")),
        ]);
        assert_eq!(
            replies[0]["result"]["supportedVersions"],
            json!([MODERN_VERSION])
        );
        assert!(replies[0]["result"]["instructions"].is_string());
        assert_eq!(replies[1]["result"]["resultType"], "complete");
        assert_eq!(replies[2]["error"]["code"], UNSUPPORTED_VERSION);
        assert_eq!(clients, [Client::Agent("Zed".into())]);
    }

    #[test]
    fn an_agent_that_never_speaks_never_connects() {
        let (replies, clients, _) =
            conversation(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })]);
        assert_eq!(replies[0]["result"]["tools"][0]["name"], "speak");
        assert!(clients.is_empty());
    }

    #[test]
    fn wrong_arguments_are_named() {
        let error = |arguments: Value| {
            message(&arguments, &[Language::English, Language::German]).unwrap_err()
        };
        assert_eq!(error(json!({ "text": " " })), "The text is empty.");
        assert_eq!(
            error(json!({ "text": "Hi", "language": "tlh", "state": "done" })),
            "Error: unknown language \"tlh\"."
        );
        assert_eq!(
            error(json!({ "text": "Hi", "language": "de" })),
            "Error: unknown state \"\"."
        );
    }

    #[test]
    fn only_languages_that_are_switched_on_are_spoken() {
        let french = json!({ "text": "Salut", "language": "fr", "state": "done" });
        assert_eq!(
            message(&french, &[Language::English, Language::German]).unwrap_err(),
            "Error: French is not switched on in Riggy's settings, only en, de."
        );
        assert!(message(&french, &[Language::French]).is_ok());
        let tool = speak_tool(&[Language::French]);
        assert_eq!(
            tool["inputSchema"]["properties"]["language"]["enum"],
            json!(["fr"])
        );
    }

    #[test]
    fn every_instruction_has_its_switch() {
        let mut agents = AgentSettings::default();
        assert_eq!(
            instructions(&agents).unwrap(),
            [SPEAKING, COMPACTING, THINKING].join("\n")
        );
        agents.instructions = false;
        agents.compacting = Compacting::Off;
        assert_eq!(instructions(&agents).unwrap(), THINKING);
        assert!(help(&agents).contains(SPEAKING));
        agents.suggest_thinking = false;
        assert_eq!(instructions(&agents), None);
    }

    #[test]
    fn agents_get_readable_names() {
        assert_eq!(agent_name("claude-code"), "Claude Code");
        assert_eq!(agent_name("codex-mcp-client"), "Codex");
        assert_eq!(agent_name("Zed"), "Zed");
        assert_eq!(agent_name("mcp"), "mcp");
    }
}
