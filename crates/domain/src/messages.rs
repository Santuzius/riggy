//! The messages on `riggy.sock` between the core and its clients: one JSON object per line. Clients send [`Request`]s, the core sends [`Event`]s. The first request is [`Request::Hello`].

use serde::{Deserialize, Serialize};

use crate::agent::{AgentState, Message, Page, Present, Said};
use crate::agent_browser::{BrowserChange, BrowserChoices};
use crate::language::Language;
use crate::monitors::Content;
use crate::settings::{Change, Settings, View, WordChange, Words};
use crate::speech::{Loudness, ServerState, Spoken, VoiceFiles};

/// Grows with every change that an agent's MCP server would misread, because that one keeps running while Riggy is updated. The core refuses clients of another version.
pub const PROTOCOL: u32 = 3;

/// Who connects to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    /// The MCP server of the agent with this name.
    Agent(String),
    /// The server with the browser tools of the agent with this name.
    Browser(String),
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
        /// The process numbers of the programs that started the client, its parent first.
        #[serde(default)]
        ancestors: Vec<u32>,
    },
    /// An agent speaks; the core answers with [`Event::Answer`].
    Speak(Message),
    /// An agent wants the user to see a page. The core answers with [`Event::PageShown`], or with [`Event::Trouble`] if it cannot be opened.
    ShowPage(Page),
    /// An agent's server with the browser tools wants to know whether the agent is done. The core answers with [`Event::LastSaid`].
    LastSaid,
    /// Riggy speaks for the user. The core answers with [`Event::Answer`] and, once the text has been played, with [`Event::Played`].
    Say {
        text: String,
        language: Language,
    },
    /// Riggy says again what an agent has said last, and shows its state again. The core answers as for [`Request::Say`].
    Repeat,
    /// The user wants to see Riggy elsewhere, or nowhere.
    Show(View),
    /// The user has closed Riggy's window, and wants to be left alone.
    Sleep,
    /// The user wants to see how Riggy looks in this state, or while it is idle, until an agent speaks again. The core answers with [`Event::Trying`].
    Try(Option<AgentState>),
    /// The user wants to see the settings. The core answers with [`Event::OpenSettings`].
    OpenSettings,
    /// The user has changed this, in the settings or by moving things.
    Change(Change),
    /// The user has changed an entry of the word list.
    Word(WordChange),
    /// The user has read this in a bubble and closes it, so it need not be spoken any more either.
    Dismiss(Spoken),
    /// The user wants the voice model of the settings on this computer.
    DownloadVoice,
    StopDownload,
    /// The user wants another browser for the agents, or other things about it.
    ChangeBrowser(BrowserChange),
    /// The user looks at what there is to choose, which may have changed: a browser was installed, for example.
    LookForBrowsers,
    /// The user wants to see the agents' browser, for example to sign in there.
    ShowBrowser,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The core does not work with this client, and why.
    Refused(String),
    /// What became of a request.
    Answer(Answer),
    /// The page of [`Request::ShowPage`] is open, and what became of its text.
    PageShown(Answer),
    /// What the agent of [`Request::LastSaid`] has said last; none if it has said nothing yet.
    LastSaid(Option<Said>),
    /// The text of [`Request::Say`] will be spoken. If not, [`Event::Trouble`] comes instead.
    Saying,
    /// The text of [`Request::Say`] has been played.
    Played,
    /// The state of [`Request::Try`] is shown.
    Trying,
    /// The agent Riggy shows, if there is one.
    Shown(Option<Present>),
    /// What the monitors of the room show, the large one first. Those that are left keep the pictures of the room.
    Monitors(Vec<Content>),
    /// All settings as they are now. If Riggy is not to be shown where this view shows it, the view takes its leave and quits, unless it is wanted again meanwhile.
    Settings(Box<Settings>),
    /// Whether Riggy sleeps: then it is neither heard nor shown, whatever the settings say.
    Asleep(bool),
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
    /// Riggy can make quieter what other programs play.
    pub can_dim: bool,
    pub servers: Servers,
    /// None while agent-web-renderer, which knows them, does not answer.
    pub browser: Option<BrowserChoices>,
}

/// The programs that agents have to start as their MCP servers, each with its arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servers {
    /// For speech.
    pub speaking: Vec<String>,
    /// For web pages.
    pub browsing: Vec<String>,
}

/// What became of an agent's text. How the user gets it is their choice and nothing the agent needs to know.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The user can hear or read it.
    Delivered,
    /// And why, as a sentence, if the agent can do something about it.
    NotDelivered(Option<String>),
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
            user: None,
        });
        let line = r#"{"speak":{"text":"Hi","language":"en","state":"done"}}"#;
        assert_eq!(serde_json::to_string(&request).unwrap(), line);
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), request);
    }

    #[test]
    fn clients_from_before_the_ancestors_are_understood() {
        let line = r#"{"hello":{"protocol":3,"client":{"agent":"Codex"}}}"#;
        let hello = Request::Hello {
            protocol: 3,
            client: Client::Agent("Codex".into()),
            ancestors: Vec::new(),
        };
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), hello);
    }
}
