//! The tool `speak`.

use std::sync::atomic::{AtomicBool, Ordering};

use riggy_domain::agent::{AgentState, Message, Visit};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, McpServer};
use riggy_domain::settings::{AgentSettings, Settings, Suggestions};
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, codes, language, text};

/// When and how an agent speaks.
const SPEAKING: &str = include_str!("../instructions/speaking.md");
const WHILE_WORKING: &str = include_str!("../instructions/while_working.md");
const ONLY_FIRST_AND_LAST: &str = include_str!("../instructions/only_first_and_last.md");
const COMPACTING: &str = include_str!("../instructions/compacting.md");
const COMPACTING_ALOUD: &str = include_str!("../instructions/compacting_aloud.md");
const THINKING: &str = include_str!("../instructions/thinking.md");
const THINKING_ALOUD: &str = include_str!("../instructions/thinking_aloud.md");
const GREETING: &str = include_str!("../instructions/greeting.md");

pub struct Speaking<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    /// Whether the user has switched it on, as the agent knows it.
    is_on: AtomicBool,
}

impl<'a> Speaking<'a> {
    pub fn new(agent: Agent<'a>, settings: &'a Present<'a>) -> Self {
        let is_on = AtomicBool::new(settings().servers.speaking);
        Self {
            agent,
            settings,
            is_on,
        }
    }

    /// Returns the status for the agent: failing to speak must never look like a failed turn.
    fn speak(&self, arguments: &Value) -> String {
        let settings = (self.settings)();
        if !settings.servers.speaking {
            return "Not delivered. The user has switched this off in Riggy's settings, so do not try again.".into();
        }
        let message = match message(arguments, &settings.speech.languages) {
            Ok(message) => message,
            Err(reason) => return format!("Not delivered. {reason}"),
        };
        match self.agent.events.spoke(&self.agent.caller(), message) {
            Answer::Delivered => "Delivered.".into(),
            Answer::NotDelivered(None) => "Not delivered.".into(),
            Answer::NotDelivered(Some(reason)) => format!("Not delivered. {reason}"),
        }
    }
}

impl Tools for Speaking<'_> {
    const NAME: &'static str = McpServer::Speaking.name();
    const TITLE: &'static str = "Riggy";
    /// Texts are spoken in the order in which they come.
    const SIDE_BY_SIDE: bool = false;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        let settings = (self.settings)();
        settings
            .servers
            .speaking
            .then(|| instructions(&settings))
            .flatten()
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let settings = (self.settings)();
        let tool = settings.servers.speaking.then(|| speak_tool(&settings));
        (tool.into_iter().collect(), false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        (tool == "speak").then(|| text(self.speak(arguments)))
    }

    fn adapt(&self) -> bool {
        let is_on = (self.settings)().servers.speaking;
        let was_on = self.is_on.swap(is_on, Ordering::Relaxed);
        if was_on && !is_on {
            // Riggy shows it no longer.
            self.agent.leave();
        }
        was_on != is_on
    }

    fn leave(&self) {
        self.agent.leave();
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
mod tests;
