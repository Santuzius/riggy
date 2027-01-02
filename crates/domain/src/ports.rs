//! What Riggy's services need from outside and offer to it. Adapters implement these traits; which one is used is decided where a process starts.

use std::fmt;
use std::io::{BufRead, Write};
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde_json::Value;

use crate::agent::{AgentId, AgentState, Caller, Message, Page, Said};
use crate::agent_browser::{BrowserChange, BrowserChoices};
use crate::agent_programs::{AgentProgram, Entered};
use crate::clicking::{Course, Step};
use crate::history::Entry;
use crate::light::SideLight;
use crate::messages::{Answer, Event, McpServer, Request};
use crate::packs::PackState;
use crate::reading::{Failure, Loaded, Manners, Pictures, Visit};
use crate::screens::{Area, Surroundings};
use crate::search::{AskFailure, Found, PageState, Query};
use crate::settings::{
    BrowserSettings, Dimming, GraphicsCard, Settings, SpeechSettings, VoiceModel, WordChange, Words,
};
use crate::skills::Skill;
use crate::speech::{Delivery, Loudness, ServerState, Utterance, VoiceFiles};
use crate::vpn::Way;

/// What Riggy learns from an agent, whatever way it takes.
pub trait AgentEvents: Send + Sync {
    /// The agent tells the user something. Its first message starts its session.
    fn spoke(&self, agent: &Caller, message: Message) -> Answer;
    /// The agent wants the user to see a page, through its server with the browser tools. An error if the page cannot be opened.
    fn shows(&self, agent: &Caller, page: Page) -> Result<Answer, String>;
    /// What the agent has said last that it is doing, for its server with the browser tools; none if it has said nothing yet.
    fn last_said(&self, agent: &Caller) -> Option<Said>;
    /// The agent does this now for another agent, which it says through a server of its own. Riggy shows `text`, a few words, as a note beside what the agent has said.
    fn helps(&self, agent: &Caller, state: AgentState, text: String);
    /// The agent has given this employee a task with this name.
    fn gave(&self, agent: &Caller, employee: &str, task: &str);
    /// The agent is gone.
    fn left(&self, agent: AgentId);
}

/// Where the user's choices are kept.
pub trait SettingsStore: Send + Sync {
    /// The defaults where nothing is kept yet; an error where it cannot be read.
    fn settings(&self) -> Result<Settings, String>;
    /// What was kept before and cannot be read is put aside, not lost.
    fn keep(&self, settings: &Settings) -> Result<(), String>;
    /// The user's own word list for this voice model, since each reads words differently. It is read each time, since the user may edit it at any moment.
    fn words(&self, model: VoiceModel) -> Words;
    /// The word list for it that comes with Riggy.
    fn default_words(&self, model: VoiceModel) -> Words;
    /// Changes one entry of the user's list for this model and leaves everything else in it as it is.
    fn change_word(&self, model: VoiceModel, change: &WordChange) -> Result<(), String>;
    /// Writes these settings and the user's own words into a file for another computer.
    fn export(&self, settings: &Settings, file: &str) -> Result<(), String>;
    /// Takes the words of such a file over into the user's lists and returns its settings.
    fn import(&self, file: &str) -> Result<Settings, String>;
}

/// Where the chat of the agents is saved.
pub trait MessageFile: Send + Sync {
    /// The oldest first; none where nothing is saved yet.
    fn entries(&self) -> Result<Vec<Entry>, String>;
    fn add(&self, entry: &Entry) -> Result<(), String>;
    /// Saves these in place of all that are there.
    fn replace(&self, entries: &[Entry]) -> Result<(), String>;
    /// Deletes all, if there are any.
    fn remove(&self) -> Result<(), String>;
}

/// The time, in seconds since 1970, UTC.
pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
    /// When today has begun where the user is.
    fn midnight(&self) -> u64;
}

/// The program that shows Riggy.
pub trait ViewProgram: Send + Sync {
    /// Sees to it that it runs on this graphics card, or not at all. What it shows it learns from the core. Returns at once.
    fn run(&self, card: Option<GraphicsCard>);
    /// Opens the window with the settings, unless it is open. Returns at once.
    fn open_settings(&self);
}

/// What the view needs from the window manager.
pub trait WindowManager: Send + Sync {
    /// Keeps the window with this X11 number above others but below full-screen ones, on all virtual desktops, and out of taskbar, pager and Alt+Tab. Returns at once.
    fn keep_as_mascot(&self, window: u32);

    /// The same for the window of a bubble, which also stays above every mascot.
    fn keep_as_bubble(&self, window: u32);

    /// Puts the window above all others that stay in front, without giving it the focus.
    fn raise(&self, window: u32);
    /// Gives the window its place and its size in one go, also beyond the edges of the screen.
    fn place(&self, window: u32, area: Area);
    /// Brings the window in front of all others and gives it the keyboard, also if it is minimised. Only for what the user has just asked for.
    fn bring_forward(&self, window: u32);
    /// As they were at most some seconds ago.
    fn surroundings(&self) -> Surroundings;
}

/// The light that the desktop around the mascot gives off.
pub trait DesktopLight {
    /// Whether this desktop tells it.
    fn is_offered(&self) -> bool;
    /// Looks at this area again and again from now on, or at nothing. The windows of this process do not count. Returns at once.
    fn watch(&self, area: Option<Area>);
    /// What came from there a moment ago; none before the first look.
    fn light(&self) -> Option<SideLight>;
}

/// Where the mouse pointer is while it is near the mascot, whatever window it is over.
pub trait Pointer {
    /// Whether this desktop tells it.
    fn is_offered(&self) -> bool;
    /// Watches this area from now on, or nothing. Returns at once.
    fn watch(&self, area: Option<Area>);
    /// Where it was a moment ago; none outside of the area.
    fn place(&self) -> Option<(i32, i32)>;
}

/// Whether Riggy starts together with the desktop.
pub trait Autostart: Send + Sync {
    fn set(&self, on: bool) -> Result<(), String>;
}

/// The desktop Riggy's tray icon is on.
pub trait Desktop: Send + Sync {
    /// Its colours are dark; false if it does not say.
    fn dark(&self) -> bool;
}

/// The voice model, running as a program of its own.
pub trait SpeechServer: Send + Sync {
    /// Sees to it that the server these settings ask for runs, or none while speech is off. Returns at once.
    fn adapt(&self, settings: &SpeechSettings);
    fn state(&self) -> ServerState;
    /// The voices to choose from; none while the server does not answer.
    fn voices(&self) -> Vec<String>;
    /// Hands the sound of the text to `samples` while the server makes it, at [`SAMPLE_RATE`], until that returns false.
    fn speech(
        &self,
        utterance: &Utterance,
        samples: &mut dyn FnMut(&[f32]) -> bool,
    ) -> Result<(), String>;
}

/// Gets the files Riggy's own speech server needs, those that the settings name.
pub trait VoiceDownload: Send + Sync {
    fn files(&self, settings: &SpeechSettings) -> VoiceFiles;
    /// Goes on where an earlier download has ended. Returns at once.
    fn start(&self, settings: &SpeechSettings);
    /// What has arrived stays for the next time.
    fn stop(&self);
}

/// Gets a part of Riggy that is updated apart from it, and its new versions.
pub trait PackDownload: Send + Sync {
    fn state(&self) -> PackState;
    /// Gets the newest version unless it is here. Returns at once.
    fn start(&self);
    /// What has arrived stays for the next time.
    fn stop(&self);
    /// Looks for a new version if that was long ago. Does nothing while there is no version at all.
    fn keep_new(&self);
}

/// The page on which the user can search in the browser.
pub trait SearchPage: Send + Sync {
    /// Keeps it at this port, or closes it without one. Tries again if the port could not be had before.
    fn keep(&self, port: Option<u16>) -> PageState;
}

/// The user's VPNs. Each connects when something needs it, and ends when nothing does any more.
pub trait Vpns: Send + Sync {
    /// From now on there are only those of these WireGuard files. Returns for each what is wrong with it, without a full stop, if that is known.
    fn keep(&self, files: &[&str]) -> Vec<Option<String>>;
}

/// The browser the agents use, with a profile of its own.
pub trait AgentBrowser: Send + Sync {
    /// Keeps the running browser's VPN routing in step with the user's settings.
    fn keep_vpn(&self, _: &crate::vpn::VpnSettings) {}
    /// Whether a URL can be opened in the running browser with these VPN settings.
    fn check_address(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    /// Does the work while a page is open in it that no other browser has, in a tab nobody sees; the work gets its address. Starts the browser minimised if it does not run.
    fn while_marked(
        &self,
        settings: &BrowserSettings,
        work: &mut dyn FnMut(&str),
    ) -> Result<(), String>;
    /// Brings it to the front, with the page in a new tab if there is one, and starts it if needed.
    fn show(&self, settings: &BrowserSettings, url: Option<&str>) -> Result<(), String>;
    /// What the user can choose about it.
    fn choices(&self, settings: &BrowserSettings) -> Result<BrowserChoices, String>;
    fn change(&self, settings: &BrowserSettings, change: &BrowserChange) -> Result<(), String>;
}

/// The search engines of the web.
pub trait SearchEngines: Send + Sync {
    /// Asks all `engines` at once, by their keys. An error is the reason without a full stop. One that does not answer is no error.
    fn ask(&self, query: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, AskFailure>;
}

/// What is on the web, as a browser shows it.
pub trait WebPages: Send + Sync {
    /// How the website at this address wants to be visited.
    fn manners(&self, address: &str) -> Manners;
    /// Loads the page with everything that belongs to it.
    fn load(&self, visit: &Visit) -> Result<Loaded, Failure>;
    /// How the page looks, loaded in the same way.
    fn pictures(&self, visit: &Visit) -> Result<Pictures, Failure>;
}

/// The tabs of one agent in the agent browser, where it clicks and types.
pub trait Hands: Send + Sync {
    /// Does the steps one after the other, until one fails.
    fn perform(&self, settings: &BrowserSettings, steps: &[Step]) -> Course;
    /// Closes the tabs.
    fn close(&self);
}

/// The agents on this computer that have a command to enter an MCP server.
pub trait AgentPrograms: Send + Sync {
    fn installed(&self) -> Vec<AgentProgram>;
    /// Enters the server, which the agent then starts with the command `start`.
    fn enter(
        &self,
        agent: AgentProgram,
        server: McpServer,
        start: &[String],
    ) -> Result<Entered, String>;
    /// Whether Codex runs this command at the end of each turn; none if Codex is not there.
    fn is_codex_held(&self, command: &str) -> Option<bool>;
    /// Has Codex run this command at the end of each turn, or not any more.
    fn hold_codex(&self, command: &str, is_on: bool) -> Result<(), String>;
}

/// The files that the user keeps for agents.
pub trait AgentFiles: Send + Sync {
    /// The skills in this folder, by their names.
    fn skills(&self, folder: &str) -> Vec<Skill>;
    /// Puts the section into this file with rules in place of the one that is there, or takes that one out. Everything else in the file stays.
    fn keep_section(&self, file: &str, section: Option<&str>) -> Result<(), String>;
}

/// A program of somebody else that agents reach through Riggy. It answers over its stdin and stdout, line by line.
pub trait ToolProgram: Send + Sync {
    /// As the user knows it.
    fn name(&self) -> &str;
    fn is_installed(&self) -> bool;
    /// Starts it. It ends when its input is closed, at the latest together with Riggy.
    fn start(&self) -> Result<Pipes, String>;
    /// The tools it had when it ran last, as it describes them, so that agents do not have to wait until it has started.
    fn known_tools(&self) -> Option<Vec<Value>>;
    fn keep_tools(&self, tools: &[Value]);
}

/// The two ends of a running [`ToolProgram`].
pub struct Pipes {
    pub input: Box<dyn Write + Send>,
    pub output: Box<dyn BufRead + Send>,
}

/// Samples per second of everything the speech server makes.
pub const SAMPLE_RATE: u32 = 24_000;

/// The loudspeakers.
pub trait SoundOutput: Send + Sync {
    /// Opens them for one text. How loud it is goes to `heard`.
    fn playback(
        &self,
        delivery: Delivery,
        heard: Sender<Loudness>,
    ) -> Result<Box<dyn Playback>, String>;
}

/// A text being played. Dropping it ends the sound.
pub trait Playback {
    fn push(&mut self, samples: &[f32]);
    /// No more samples come.
    fn finish(&mut self);
    /// Everything has been heard.
    fn played(&self) -> bool;
}

/// What other programs play.
pub trait OtherSounds: Send + Sync {
    /// Whether Riggy can change how loud it is on this computer.
    fn is_offered(&self) -> bool;
    /// Makes it quieter, or as loud as before again. Returns at once.
    fn dim(&self, dimming: Option<Dimming>);
}

/// A client's connection to the core.
pub trait CoreLink: Send {
    fn send(&mut self, request: &Request) -> Result<(), LinkClosed>;
    /// The next event, or none if none arrives within `wait`.
    fn event(&mut self, wait: Duration) -> Result<Option<Event>, LinkClosed>;
}

/// The core does not run, has quit or refused the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkClosed(pub String);

impl fmt::Display for LinkClosed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LinkClosed {}
