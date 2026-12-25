//! The messages on `riggy.sock` between the core and its clients: one JSON object per line. Clients send [`Request`]s, the core sends [`Event`]s. The first request is [`Request::Hello`].

use serde::{Deserialize, Serialize};

use crate::agent::{AgentSession, AgentState, Message};
use crate::language::Language;
use crate::settings::{MascotSettings, View, ViewSettings};
use crate::speech::{Loudness, Spoken};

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
    /// The user on the command line.
    Terminal,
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
    /// Riggy speaks for the user. The core answers with [`Event::Answer`] and, once the text has been played, with [`Event::Played`].
    Say {
        text: String,
        language: Language,
    },
    /// The user wants to see Riggy elsewhere, or closes the view.
    Show(View),
    /// The user wants to see how Riggy looks in this state, or while it is idle, until an agent speaks again. The core answers with [`Event::Trying`].
    Try(Option<AgentState>),
    /// The user has moved, turned or resized the mascot.
    Mascot(MascotSettings),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The core does not work with this client, and why.
    Refused(String),
    /// What became of a request.
    Answer(Answer),
    /// The text of [`Request::Say`] has been played.
    Played,
    /// The state of [`Request::Try`] is shown.
    Trying,
    /// The agent Riggy works for now; none while it is idle.
    Shown(Option<AgentSession>),
    /// Where and how Riggy is shown now. With [`View::Off`] the view takes its leave and quits, unless it is shown again meanwhile.
    View(ViewSettings),
    /// Riggy starts to say this; none when it falls silent.
    Speaking(Option<Spoken>),
    /// Comes about fifty times a second while Riggy speaks.
    Loudness(Loudness),
}

/// What became of a text to speak.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Speaking,
    /// Nothing is spoken, and why, as a sentence.
    Silent(String),
}

#[cfg(test)]
mod tests {
    use super::*;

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
