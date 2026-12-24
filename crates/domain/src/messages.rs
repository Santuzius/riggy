//! The messages on `riggy.sock` between the core and its clients: one JSON object per line. Clients send [`Request`]s, the core sends [`Event`]s. The first request is [`Request::Hello`].

use serde::{Deserialize, Serialize};

use crate::agent::{AgentSession, Message};

/// Grows with every change an older program would misread. The core refuses clients of another version.
pub const PROTOCOL: u32 = 1;

/// Who connects to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    /// The MCP server of the agent with this name.
    Agent(String),
    /// A window that shows Riggy. It gets everything it shows as events, first the present state.
    View,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Request {
    Hello {
        protocol: u32,
        client: Client,
    },
    /// An agent speaks; the core answers with [`Event::Answer`].
    Speak(Message),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The core does not work with this client, and why.
    Refused(String),
    /// What became of a request.
    Answer(Answer),
    /// The agent Riggy works for now; none while it is idle.
    Shown(Option<AgentSession>),
}

/// What became of a text to speak.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Speaking,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::AgentState;
    use crate::language::Language;

    #[test]
    fn requests_keep_their_written_form() {
        let request = Request::Speak(Message {
            text: "Hi".into(),
            language: Language::English,
            state: AgentState::Done,
        });
        let line = r#"{"speak":{"text":"Hi","language":"en","state":"done"}}"#;
        assert_eq!(serde_json::to_string(&request).unwrap(), line);
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), request);
    }
}
