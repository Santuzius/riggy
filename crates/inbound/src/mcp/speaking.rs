//! The tool `speak`. What an agent says is passed on to the core.

use std::sync::Mutex;
use std::time::Duration;

use riggy_domain::agent::{AgentState, Message, Visit};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Client, Event, Request};
use riggy_domain::ports::LinkClosed;
use riggy_domain::settings::{AgentSettings, Settings, Suggestions};
use serde_json::{Value, json};

use super::{Connect, Core, Effect, Present, Tools, annotations, codes, language, text};

/// When and how an agent speaks.
const SPEAKING: &str = include_str!("instructions.md");
const WHILE_WORKING: &str = include_str!("while_working.md");
const ONLY_FIRST_AND_LAST: &str = include_str!("only_first_and_last.md");
const COMPACTING: &str = include_str!("compacting.md");
const COMPACTING_ALOUD: &str = include_str!("compacting_aloud.md");
const THINKING: &str = include_str!("thinking.md");
const THINKING_ALOUD: &str = include_str!("thinking_aloud.md");
const GREETING: &str = include_str!("greeting.md");
/// How long the core may take for an answer.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Speaking<'a> {
    settings: &'a Present<'a>,
    core: Mutex<Core<'a>>,
    agent: Mutex<String>,
}

impl<'a> Speaking<'a> {
    pub fn new(connect: &'a Connect<'a>, settings: &'a Present<'a>) -> Self {
        Self {
            settings,
            core: Mutex::new(Core::new(connect)),
            agent: Mutex::new("Agent".into()),
        }
    }

    /// Hands a text to the core. Returns the status for the agent: failing to speak must never look like a failed turn.
    fn speak(&self, arguments: &Value) -> String {
        let message = match message(arguments, &(self.settings)().speech.languages) {
            Ok(message) => message,
            Err(reason) => return format!("Not delivered. {reason}"),
        };
        let client = Client::Agent(self.agent.lock().unwrap().clone());
        let answer = self.core.lock().unwrap().answer(
            &client,
            &Request::Speak(message),
            PATIENCE,
            |event| match event {
                Event::Answer(answer) => Some(answer),
                _ => None,
            },
        );
        match answer {
            Ok(Answer::Delivered) => "Delivered.".into(),
            Ok(Answer::NotDelivered(None)) => "Not delivered.".into(),
            Ok(Answer::NotDelivered(Some(reason))) => format!("Not delivered. {reason}"),
            Err(LinkClosed(reason)) => format!("Not delivered. {reason}."),
        }
    }
}

impl Tools for Speaking<'_> {
    const NAME: &'static str = "riggy";
    const TITLE: &'static str = "Riggy";
    /// Texts are spoken in the order in which they come.
    const SIDE_BY_SIDE: bool = false;

    fn meet(&self, agent: &str) {
        *self.agent.lock().unwrap() = agent.into();
    }

    fn instructions(&self) -> Option<String> {
        instructions(&(self.settings)())
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        (vec![speak_tool(&(self.settings)())], false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        (tool == "speak").then(|| text(self.speak(arguments)))
    }
}

fn speak_tool(settings: &Settings) -> Value {
    let languages = codes(&settings.speech.languages);
    let mut tool = json!({
        "name": "speak",
        "description": "Tell the user a very short spoken summary of your message and show what you are doing. Returns at once whether it reaches them.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "text": { "type": "string", "description": "Plain text to speak." },
                "language": { "type": "string", "enum": languages, "description": "Language of the text." },
                "state": { "type": "string", "enum": AgentState::ALL.map(AgentState::name), "description": "What you are doing now." },
            },
            "required": ["text", "language", "state"],
        },
        "annotations": annotations(Effect::Riggy),
        // Claude Code would look for the tool first, but every turn begins with it.
        "_meta": { "anthropic/alwaysLoad": true },
    });
    if settings.start.with_greeting {
        tool["inputSchema"]["properties"]["user"] = json!({
            "type": "string",
            "enum": Visit::ALL.map(Visit::name),
            "description": "Leave it out unless the user's latest message greets you, also together with a request (`arrives`, in your first call), or says goodbye (`leaves`, in your last call). Riggy comes and goes with the user. Thanks alone are no goodbye.",
        });
    }
    tool
}

/// What the agent is told to do; none if everything is switched off.
fn instructions(settings: &Settings) -> Option<String> {
    let agents = &settings.agents;
    let parts = [
        (agents.instructions, SPEAKING),
        (
            agents.instructions && agents.speak_while_working,
            WHILE_WORKING,
        ),
        (
            agents.instructions && !agents.speak_while_working,
            ONLY_FIRST_AND_LAST,
        ),
        (agents.compacting != Suggestions::Off, COMPACTING),
        (
            agents.compacting == Suggestions::SuggestAloud,
            COMPACTING_ALOUD,
        ),
        (agents.thinking != Suggestions::Off, THINKING),
        (agents.thinking == Suggestions::SuggestAloud, THINKING_ALOUD),
        (settings.start.with_greeting, GREETING),
    ];
    let wanted: Vec<&str> = parts
        .into_iter()
        .filter_map(|(on, text)| on.then_some(text))
        .collect();
    (!wanted.is_empty()).then(|| wanted.join("\n"))
}

/// The help of `riggy mcp`. It always explains how to speak, since users who switch those instructions off may point their agent here.
pub fn help(settings: &Settings) -> String {
    let shown = Settings {
        agents: AgentSettings {
            instructions: true,
            ..settings.agents.clone()
        },
        ..settings.clone()
    };
    format!(
        "riggy mcp: MCP server (stdio) with the tool `speak(text, language, state)`, which tells the user a short text through Riggy and shows what the agent is doing.\n\nUsage: riggy mcp [--help]\n\n# Instructions for the agent\n\n{}",
        instructions(&shown).unwrap_or_default()
    )
}

/// The message in the arguments of the tool, or what is wrong with them.
fn message(arguments: &Value, languages: &[Language]) -> Result<Message, String> {
    let text = arguments["text"].as_str().unwrap_or_default().trim();
    if text.is_empty() {
        return Err("The text is empty.".into());
    }
    let language = language(arguments, languages)?;
    let state = arguments["state"]
        .as_str()
        .unwrap_or_default()
        .parse()
        .map_err(|err| format!("Error: {err}."))?;
    // Some agents fill in every field.
    let user = arguments["user"].as_str().filter(|user| !user.is_empty());
    let user = user
        .map(str::parse)
        .transpose()
        .map_err(|err| format!("Error: {err}."))?;
    Ok(Message {
        text: text.into(),
        language,
        state,
        user,
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use riggy_domain::ports::CoreLink;
    use riggy_domain::settings::Settings;

    use super::super::{MODERN_VERSION, UNSUPPORTED_VERSION, serve};
    use super::*;

    /// [Claude Code](https://code.claude.com/docs/en/mcp) cuts off what is longer.
    const LONGEST: usize = 4096;

    /// A core that delivers everything and keeps what it was sent.
    struct FakeLink(Arc<Mutex<Vec<Request>>>);

    impl CoreLink for FakeLink {
        fn send(&mut self, request: &Request) -> Result<(), LinkClosed> {
            self.0.lock().unwrap().push(request.clone());
            Ok(())
        }

        fn event(&mut self, _: Duration) -> Result<Option<Event>, LinkClosed> {
            Ok(Some(Event::Answer(Answer::Delivered)))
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
        let speaking = Speaking::new(&connect, &Settings::default);
        serve(&speaking, input.as_bytes(), &mut output).unwrap();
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
            json!({ "content": [{ "type": "text", "text": "Delivered." }] })
        );
        assert_eq!(clients, [Client::Agent("Claude Code".into())]);
        let message = Message {
            text: "Done.".into(),
            language: Language::English,
            state: AgentState::Done,
            user: None,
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
        let tool = &replies[0]["result"]["tools"][0];
        assert_eq!(tool["name"], "speak");
        assert_eq!(tool["_meta"]["anthropic/alwaysLoad"], true);
        assert_eq!(tool["annotations"]["destructiveHint"], false);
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
        let mut settings = Settings::default();
        settings.speech.languages = vec![Language::French];
        let tool = speak_tool(&settings);
        assert_eq!(
            tool["inputSchema"]["properties"]["language"]["enum"],
            json!(["fr"])
        );
    }

    #[test]
    fn every_instruction_has_its_switch() {
        let mut settings = Settings::default();
        assert_eq!(
            instructions(&settings).unwrap(),
            [SPEAKING, WHILE_WORKING, COMPACTING, THINKING, GREETING].join("\n")
        );
        settings.agents.speak_while_working = false;
        assert_eq!(
            instructions(&settings).unwrap(),
            [
                SPEAKING,
                ONLY_FIRST_AND_LAST,
                COMPACTING,
                THINKING,
                GREETING
            ]
            .join("\n")
        );
        settings.start.with_greeting = false;
        settings.agents.instructions = false;
        assert_eq!(
            instructions(&settings).unwrap(),
            [COMPACTING, THINKING].join("\n")
        );
        settings.agents.compacting = Suggestions::SuggestAloud;
        assert_eq!(
            instructions(&settings).unwrap(),
            [COMPACTING, COMPACTING_ALOUD, THINKING].join("\n")
        );
        settings.agents.compacting = Suggestions::Off;
        assert_eq!(instructions(&settings).unwrap(), THINKING);
        assert!(help(&settings).contains(SPEAKING));
        settings.agents.thinking = Suggestions::SuggestAloud;
        assert_eq!(
            instructions(&settings).unwrap(),
            [THINKING, THINKING_ALOUD].join("\n")
        );
        settings.agents.thinking = Suggestions::Off;
        assert_eq!(instructions(&settings), None);
    }

    #[test]
    fn no_agent_gets_only_a_part_of_the_instructions() {
        let mut all = Settings::default();
        all.agents.compacting = Suggestions::SuggestAloud;
        all.agents.thinking = Suggestions::SuggestAloud;
        for speak_while_working in [true, false] {
            all.agents.speak_while_working = speak_while_working;
            assert!(instructions(&all).unwrap().chars().count() < LONGEST);
        }
    }
}
