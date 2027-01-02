//! The messages on `riggy.sock` between the core and its clients: one JSON object per line. Clients send [`Request`]s, the core sends [`Event`]s. The first request is [`Request::Hello`]. After it, the connection of an agent carries the messages of MCP instead.

use serde::{Deserialize, Serialize};

use crate::agent::{AgentState, Present};
use crate::agent_browser::{BrowserChange, BrowserChoices};
use crate::agent_programs::{AgentProgram, HOLD_CODEX};
use crate::greeting::Scene;
use crate::history::Entry;
use crate::language::Language;
use crate::packs::PackState;
use crate::search::{PageState, Query};
use crate::settings::{Change, Settings, View, WordChange, Words};
use crate::skills::SkillOutline;
use crate::speech::{Loudness, ServerState, Spoken, VoiceFiles};

/// Grows with every change that a client would misread. An agent's end of the connection keeps running while Riggy is updated, but it only passes lines on, so few changes concern it. Version 4 through 7 relays still use the same MCP messages.
pub const PROTOCOL: u32 = 8;

/// Who connects to the core.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    /// An agent that uses this MCP server. It says itself who it is, as MCP has it.
    Agent(McpServer),
    /// A window that shows Riggy. It gets everything it shows as events, first the present state.
    View,
    /// The window with the settings alone. It gets the same events.
    Settings,
    /// The user on the command line.
    Terminal,
}

/// The MCP servers that Riggy offers to agents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum McpServer {
    /// The voice, and what the agent is doing.
    Speaking,
    /// Everything around web pages.
    Browsing,
    /// Finding web pages.
    Searching,
    /// The user's skills.
    Library,
    /// Work that agents hand to each other.
    Delegating,
    /// Programs with windows, on a desktop that only the agent sees.
    Desktop,
}

impl McpServer {
    pub const ALL: [Self; 6] = [
        Self::Speaking,
        Self::Searching,
        Self::Browsing,
        Self::Library,
        Self::Delegating,
        Self::Desktop,
    ];

    /// As agents know it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Speaking => "riggy",
            Self::Browsing => "riggy-browser",
            Self::Searching => "riggy-search",
            Self::Library => "riggy-library",
            Self::Delegating => "riggy-agents",
            Self::Desktop => "riggy-desktop",
        }
    }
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
    /// Riggy speaks for the user. The core answers with [`Event::Saying`] and, once the text has been played, with [`Event::Played`].
    Say {
        text: String,
        language: Language,
    },
    /// Wake and show this Riggy and speak with its voice.
    SayAs {
        agent: AgentProgram,
        text: String,
        language: Language,
    },
    /// The user wants to hear how this agent sounds.
    Listen {
        agent: AgentProgram,
        text: String,
        language: Language,
    },
    /// Riggy says again what the agent of this Riggy has said last, or any agent, and shows its state again. The core answers as for [`Request::Say`].
    Repeat(Option<AgentProgram>),
    /// The user wants to show or hide all mascots.
    Show(View),
    /// The user wants to see how Riggy looks in this state, or while it is idle, until an agent speaks again. The core answers with [`Event::Trying`].
    Try(Option<AgentState>),
    /// Wake and show just this Riggy, keeping its current state.
    Appear(AgentProgram),
    /// As with Try, but for one Riggy until its own agent speaks.
    TryAs {
        agent: AgentProgram,
        state: Option<AgentState>,
    },
    /// The user searches the web on the command line. The core answers with [`Event::Found`], or with [`Event::Trouble`].
    Search(Query),
    /// The user wants to see the settings. The core answers with [`Event::OpenSettings`].
    OpenSettings,
    /// The employer with this name wants to know when a task it has handed out has ended. The core answers with [`Event::News`] as soon as that is so.
    WaitForReports(String),
    /// The employee with this name wants to know when it has to ask for its next task. The core answers with [`Event::News`] as soon as that is so.
    WaitForTasks(String),
    /// Codex wants to end a turn in the conversation with this name. The core answers with [`Event::News`]: with a text for Codex once there is a task for it, or with an empty one if it has nothing to wait for.
    HoldCodex(String),
    /// The user wants Codex to run Riggy's command at the end of each turn, or not any more.
    WakeCodex(bool),
    /// The user has changed this, in the settings or by moving things.
    Change(Change),
    /// The user has changed an entry of the word list.
    Word(WordChange),
    /// The user has read this in a bubble and closes it, so it need not be spoken any more either.
    Dismiss(Spoken),
    /// The user wants the voice model of the settings on this computer.
    DownloadVoice,
    StopDownload,
    /// The user wants the newest version of the program that asks the search engines.
    UpdateSearch,
    StopSearchUpdate,
    /// The user wants the newest plugins for websites.
    UpdatePlugins,
    StopPluginsUpdate,
    /// The user wants the newest version of the browser that reads pages.
    UpdateReader,
    StopReaderUpdate,
    /// The user wants another browser for the agents, or other things about it.
    ChangeBrowser(BrowserChange),
    /// The user looks at what there is to choose, which may have changed: a browser was installed, for example.
    LookForBrowsers,
    /// The user wants to see the agents' browser, for example to sign in there.
    ShowBrowser,
    /// Opens a page from the command line in the agent browser of the running core.
    Browse(Option<String>),
    /// The setup asks whether the user wants to see these Riggies, which come and greet them.
    Greet(Scene),
    /// The user wants to see them, and they are glad.
    Welcome,
    /// The Riggies that have greeted the user leave. They also do when the settings are closed.
    EndGreeting,
    /// The user wants the settings and their own words in this file. The core answers with [`Event::Exported`].
    Export(String),
    /// The user wants those of this file. The core answers with [`Event::Imported`].
    Import(String),
    /// The user wants to begin anew. Their own words, VPNs and downloads stay.
    Reset,
    /// The user wants Riggy to enter this server into the agent with its own command. The core answers with [`Event::Entered`].
    Enter {
        agent: AgentProgram,
        server: McpServer,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Event {
    /// The core does not work with this client, and why.
    Refused(String),
    /// The text of [`Request::Say`] will be spoken. If not, [`Event::Trouble`] comes instead.
    Saying,
    /// The text of [`Request::Say`] has been played.
    Played,
    /// The state of [`Request::Try`] is shown.
    Trying,
    /// What the agent of [`Request::WaitForReports`], [`Request::WaitForTasks`] or [`Request::HoldCodex`] has to know, as a text for it.
    News(String),
    /// What [`Request::Search`] has found, as a text for the user.
    Found(String),
    Browsed,
    /// There is no news yet. The core finds out by this whether the client is still there.
    NoNews,
    /// One session per program, the one for a shared avatar first. An empty list means idle.
    Shown(Vec<Present>),
    /// Where the Riggies stand that greet the user in the setup, whatever the settings say; empty without a greeting.
    Scene(Scene),
    /// The figures that are awake, exist and should be seen now. Without any the view takes its leave and quits, unless it is wanted again meanwhile.
    Figures(Vec<AgentProgram>),
    /// All settings as they are now.
    Settings(Box<Settings>),
    /// Which existing Riggies sleep; while all sleep the common voice and view are stopped.
    Asleep {
        all: bool,
        programs: Vec<AgentProgram>,
    },
    Words(Words),
    /// The whole chat of the agents, the oldest entry first. Only windows with the settings get it.
    History(Vec<Entry>),
    /// The chat has a new entry.
    Told(Entry),
    /// Entries of the chat that were older than these are gone; with none, all are.
    Forgotten {
        oldest: Option<u64>,
    },
    /// What the user can choose from.
    Offer(Box<Offer>),
    /// The user wants to see the settings.
    OpenSettings,
    /// Something the user wanted did not work, and why, as a sentence.
    Trouble(String),
    /// The settings are in this file now.
    Exported(String),
    /// The settings are those of the file now.
    Imported,
    /// What became of [`Request::Enter`], as a sentence.
    Entered {
        agent: AgentProgram,
        server: McpServer,
        outcome: String,
    },
    /// Riggy starts to say this; none when it falls silent.
    Speaking {
        program: Option<String>,
        spoken: Option<Spoken>,
        /// A view joining mid-sentence needs the voice, but its bubbles already came with Shown.
        already_playing: bool,
    },
    /// Comes about fifty times a second while Riggy speaks.
    Loudness {
        program: Option<String>,
        moment: Loudness,
    },
}

/// What there is on this computer, for the settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Offer {
    pub server: ServerState,
    /// None while the speech server does not answer.
    pub voices: Vec<String>,
    /// Those of the model in the settings.
    pub voice_files: VoiceFiles,
    #[serde(default)]
    pub search: PackState,
    /// The plugins for websites.
    #[serde(default)]
    pub plugins: PackState,
    /// The browser that reads pages.
    #[serde(default)]
    pub reader: PackState,
    #[serde(default)]
    pub search_page: PageState,
    /// The VPNs that cannot be used, by their files, and why.
    #[serde(default)]
    pub vpn_faults: Vec<(String, String)>,
    /// Riggy can make quieter what other programs play.
    pub can_dim: bool,
    pub servers: Servers,
    /// None while the choices cannot be read.
    pub browser: Option<BrowserChoices>,
    /// Those whose command is there, so that Riggy can enter its servers itself.
    pub agents: Vec<AgentProgram>,
    /// Whether Codex waits for tasks in a command of Riggy, so that its model is not asked meanwhile; none if there is no Codex.
    #[serde(default)]
    pub wakes_codex: Option<bool>,
    /// Those of the user; none while no agent gets any.
    pub skills: Vec<SkillOutline>,
    /// Where Riggy could not keep its section, and why.
    pub rules_trouble: Vec<(AgentProgram, String)>,
}

/// The programs that agents have to start as their MCP servers, each with its arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Servers {
    /// For speech.
    pub speaking: Vec<String>,
    /// For web pages.
    pub browsing: Vec<String>,
    /// For finding web pages.
    #[serde(default)]
    pub searching: Vec<String>,
    /// For skills.
    pub library: Vec<String>,
    /// For work that agents hand to each other.
    #[serde(default)]
    pub delegating: Vec<String>,
    /// For programs with windows.
    #[serde(default)]
    pub desktop: Vec<String>,
}

impl Servers {
    pub fn start(&self, server: McpServer) -> &[String] {
        match server {
            McpServer::Speaking => &self.speaking,
            McpServer::Browsing => &self.browsing,
            McpServer::Searching => &self.searching,
            McpServer::Library => &self.library,
            McpServer::Delegating => &self.delegating,
            McpServer::Desktop => &self.desktop,
        }
    }

    /// The command that Codex runs at the end of each turn, so that Riggy can hold it.
    pub fn holding_codex(&self) -> String {
        let program = self.delegating.first().map_or("riggy", String::as_str);
        format!("{} {HOLD_CODEX}", quoted(program))
    }
}

/// `word` as a shell reads it.
pub fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// What became of an agent's text. How the user gets it is their choice and nothing the agent needs to know.
#[derive(Clone, Debug, PartialEq, Eq)]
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
        let request = Request::Say {
            text: "Hi".into(),
            language: Language::English,
        };
        let line = r#"{"say":{"text":"Hi","language":"en"}}"#;
        assert_eq!(serde_json::to_string(&request).unwrap(), line);
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), request);
    }

    #[test]
    fn agents_without_ancestors_are_understood() {
        let line = r#"{"hello":{"protocol":4,"client":{"agent":"browsing"}}}"#;
        let hello = Request::Hello {
            protocol: 4,
            client: Client::Agent(McpServer::Browsing),
            ancestors: Vec::new(),
        };
        assert_eq!(serde_json::from_str::<Request>(line).unwrap(), hello);
    }
}
