//! The messages on `riggy.sock` between the core and its clients: one JSON object per line. Clients send [`Request`]s, the core sends [`Event`]s. The first request is [`Request::Hello`].

use serde::{Deserialize, Serialize};

use crate::agent::{AgentSession, AgentState, Message};
use crate::language::Language;
use crate::monitors::Content;
use crate::settings::{Change, Settings, View, WordChange, Words};
use crate::speech::{Loudness, ServerState, Spoken, VoiceFiles};

/// Grows with every change that an agent's MCP server would misread, because that one keeps running while Riggy is updated. The core refuses clients of another version.
pub const PROTOCOL: u32 = 2;

/// Who connects to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    /// The MCP server of the agent with this name.
    Agent(String),
    /// A window that shows Riggy. It gets everything it shows as events, first the present state.
    View,
    /// The window with the settings alone. It gets the same events.
    Settings,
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
    /// The user wants to see the settings. The core answers with [`Event::OpenSettings`].
    OpenSettings,
    /// The user has changed this, in the settings or by moving things.
    Change(Change),
    /// The user has changed an entry of the word list.
    Word(WordChange),
    /// The user wants the voice model of the settings on this computer.
    DownloadVoice,
    StopDownload,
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
    /// What the monitors of the room show, the large one first. Those that are left keep the pictures of the room.
    Monitors(Vec<Content>),
    /// All settings as they are now. If Riggy is not to be shown where this view shows it, the view takes its leave and quits, unless it is wanted again meanwhile.
    Settings(Box<Settings>),
    Words(Words),
    /// What the user can choose from.
    Offer(Offer),
    /// The user wants to see the settings.
    OpenSettings,
    /// Something the user wanted did not work, and why, as a sentence.
    Trouble(String),
    /// Riggy starts to say this; none when it falls silent.
    Speaking(Option<Spoken>),
    /// Comes about fifty times a second while Riggy speaks.
    Loudness(Loudness),
}

/// What there is on this computer, for the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub server: ServerState,
    /// None while the speech server does not answer.
    pub voices: Vec<String>,
    /// Those of the model in the settings.
    pub voice_files: VoiceFiles,
    /// Builds for developers may have none.
    pub has_room: bool,
    /// The program that agents have to start as their MCP server, with its arguments.
    pub mcp_command: Vec<String>,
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
