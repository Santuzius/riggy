//! What the user can choose, with the defaults of a fresh Riggy.

mod agents;
mod change;
mod mascot;
mod speech;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::agent_programs::AgentProgram;
use crate::history::MessageSettings;
use crate::look::CommonLook;
use crate::messages::McpServer;
use crate::reading::ReadingSettings;
use crate::rules::RulesSettings;
use crate::search::SearchSettings;
use crate::skills::SkillSettings;
use crate::speech::ServerState;
use crate::vpn::VpnSettings;

pub use agents::{AgentSettings, Suggestions};
pub use change::Change;
pub use mascot::{Bubbles, MascotPlace, MascotSettings, Place};
pub use speech::{
    Dimming, EffectNoise, EffectStrength, SpeechSettings, VoiceModel, VoiceSettings, WordChange,
    Words,
};
pub use view::{Colours, GraphicsCard, View, ViewSettings};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The user has seen the settings once. A file from before this was kept counts as that.
    #[serde(default = "yes")]
    pub set_up: bool,
    pub speech: SpeechSettings,
    /// An agent can use its own voice and effects. Without an entry it uses the usual voice.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub agent_voices: BTreeMap<AgentProgram, VoiceSettings>,
    pub servers: ServerSettings,
    pub agents: AgentSettings,
    pub rules: RulesSettings,
    pub skills: SkillSettings,
    pub messages: MessageSettings,
    pub search: SearchSettings,
    pub reading: ReadingSettings,
    pub browser: BrowserSettings,
    pub vpn: VpnSettings,
    pub view: ViewSettings,
    pub start: StartSettings,
}

fn yes() -> bool {
    true
}

impl Settings {
    /// Those of a new Riggy: every feature is off and no agent is there until the user has chosen them. Each Riggy has a voice of its own. What is missing in a file has the defaults instead, so that an update keeps what was in use.
    pub fn fresh() -> Self {
        let mut settings = Self {
            servers: ServerSettings {
                speaking: false,
                browsing: false,
                searching: false,
                library: false,
                delegating: false,
                desktop: false,
            },
            ..Self::default()
        };
        settings.agents.used.clear();
        settings.speech.on = false;
        settings.speech.voice = VoiceSettings::usual(AgentProgram::HOST);
        settings.view.shown = View::Off;
        for agent in AgentProgram::ALL {
            let voice = VoiceSettings::usual(agent);
            settings.agent_voices.insert(agent, voice);
            let place = MascotPlace {
                size: MascotPlace::FIRST_SIZE,
                ..MascotPlace::default()
            };
            settings.view.agent_places.insert(agent, place);
        }
        settings
    }

    /// These settings with everything that cannot work replaced: the user may write anything into the file.
    pub fn usable(mut self) -> Self {
        let default = SpeechSettings::default();
        let speech = &mut self.speech;
        speech.voice.make_usable();
        speech.pause = within(speech.pause, (0.0, 60.0), default.pause);
        speech.dimming = within(speech.dimming, (0.0, 1.0), default.dimming);
        for voice in self.agent_voices.values_mut() {
            voice.make_usable();
        }
        if speech.languages.is_empty() {
            speech.languages = default.languages;
        }

        let usual = MascotSettings::default();
        let mascot = &mut self.view.mascot;
        let (smallest, largest) = MascotSettings::BUBBLE_TEXTS;
        mascot.bubble_text = mascot.bubble_text.clamp(smallest, largest);
        let times = MascotSettings::FLIGHT_TIMES;
        mascot.flight_time = within(mascot.flight_time, times, usual.flight_time);
        let distances = MascotSettings::POINTER_DISTANCES;
        mascot.pointer_distance =
            within(mascot.pointer_distance, distances, usual.pointer_distance);
        let speeds = MascotSettings::POINTER_SPEEDS;
        mascot.pointer_speed = within(mascot.pointer_speed, speeds, usual.pointer_speed);

        for place in self.view.agent_places.values_mut() {
            place.make_usable();
        }

        let look = &mut self.view.look;
        look.holo_strength = within(look.holo_strength, (0.0, 5.0), 1.0);
        look.body_light_strength = within(look.body_light_strength, (0.0, 5.0), 1.0);
        let movements = (0.0, CommonLook::MOST_MOVEMENT);
        look.movement = within(look.movement, movements, CommonLook::default().movement);
        self
    }
}

/// The value within these limits, or the usual one if it is no number.
fn within(value: f32, (least, most): (f32, f32), usual: f32) -> f32 {
    if value.is_finite() {
        value.clamp(least, most)
    } else {
        usual
    }
}

impl Settings {
    /// Whether the main server tells agents to do anything.
    pub fn has_instructions(&self) -> bool {
        let agents = &self.agents;
        let suggestions = [agents.thinking, agents.compacting];
        agents.instructions
            || self.start.with_greeting
            || suggestions.iter().any(|&choice| choice != Suggestions::Off)
    }

    /// The servers that the user's agents have to know. Teamwork needs two of them.
    pub fn servers_to_enter(&self) -> Vec<McpServer> {
        let is_of_use = |server| server != McpServer::Delegating || self.agents.are_several();
        let servers = McpServer::ALL.into_iter();
        servers
            .filter(|&server| self.servers.has(server) && is_of_use(server))
            .collect()
    }

    /// Whether Codex may have to wait for tasks as an employee.
    pub fn may_employ_codex(&self) -> bool {
        self.servers.delegating
            && self.agents.are_several()
            && self.agents.used.contains(&AgentProgram::Codex)
    }

    /// Lets agents say what they do if the user can hear or see it.
    pub fn let_speak_if_noticed(&mut self) {
        self.servers.speaking = self.speech.on || self.view.shown != View::Off;
    }

    /// Whether any agent gets skills from Riggy.
    pub fn hand_out_skills(&self) -> bool {
        self.servers.library || self.rules.are_kept()
    }

    /// Whether the user can read what an agent says in a bubble while the speech server is in this state.
    pub fn show_texts(&self, server: &ServerState) -> bool {
        match self.view.shown {
            View::Off => false,
            View::Mascot => {
                let has_voice = self.speech.have_voice(server);
                self.view.mascot.bubbles.are_shown(has_voice)
            }
        }
    }

    /// The agent's own voice, or the default voice if it has no settings of its own.
    pub fn voice(&self, agent: Option<AgentProgram>) -> &VoiceSettings {
        agent
            .and_then(|agent| self.agent_voices.get(&agent))
            .unwrap_or(&self.speech.voice)
    }
}

/// Which MCP servers offer their tools to agents. One that is switched off stays in the agents' own files, but it has no tools and starts no program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServerSettings {
    /// The voice, and what the agent is doing.
    pub speaking: bool,
    /// Everything around web pages.
    pub browsing: bool,
    /// Finding web pages.
    pub searching: bool,
    /// The user's skills.
    pub library: bool,
    /// Work that agents hand to each other.
    pub delegating: bool,
    /// Programs with windows, on a desktop that only the agent sees.
    pub desktop: bool,
}

impl ServerSettings {
    pub fn has(&self, server: McpServer) -> bool {
        match server {
            McpServer::Speaking => self.speaking,
            McpServer::Browsing => self.browsing,
            McpServer::Searching => self.searching,
            McpServer::Library => self.library,
            McpServer::Delegating => self.delegating,
            McpServer::Desktop => self.desktop,
        }
    }
}

/// Those that were there before they could be switched off are on.
impl Default for ServerSettings {
    fn default() -> Self {
        Self {
            speaking: true,
            browsing: true,
            searching: false,
            library: false,
            delegating: false,
            desktop: false,
        }
    }
}

/// What clicks and types in the agent browser.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserSettings {
    /// The server of Browser MCP with its arguments. Empty for the usual one, so that an update of Riggy can change it.
    pub browser_mcp: Vec<String>,
    /// Browser MCP clicks and types in place of Riggy itself.
    pub use_browser_mcp: bool,
}

impl BrowserSettings {
    pub fn browser_mcp(&self) -> Vec<String> {
        if self.browser_mcp.is_empty() {
            ["npx", "--yes", "@browsermcp/mcp@2.4.0"]
                .map(Into::into)
                .into()
        } else {
            self.browser_mcp.clone()
        }
    }
}

/// Up to version 0.9 bubbles were only on or off.
fn bubbles<'de, D: Deserializer<'de>>(written: D) -> Result<Bubbles, D::Error> {
    once_a_switch(written, Bubbles::Always, Bubbles::Never)
}

/// Up to version 0.12 thinking levels were only suggested or not.
fn thinking<'de, D: Deserializer<'de>>(written: D) -> Result<Suggestions, D::Error> {
    once_a_switch(written, Suggestions::Suggest, Suggestions::Off)
}

/// A choice that was a switch in earlier versions: `on` and `off` are what its positions mean now.
fn once_a_switch<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    written: D,
    on: T,
    off: T,
) -> Result<T, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Written<T> {
        Switch(bool),
        Choice(T),
    }
    Ok(match Written::deserialize(written)? {
        Written::Switch(true) => on,
        Written::Switch(false) => off,
        Written::Choice(choice) => choice,
    })
}

/// When Riggy starts and wakes by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartSettings {
    pub at_login: bool,
    /// Riggy comes when the user greets an agent, and goes when they say goodbye.
    pub with_greeting: bool,
    /// Riggy comes as soon as an agent has something to say. Up to version 0.9 it only ran if this was on.
    pub with_agent: bool,
}

impl Default for StartSettings {
    fn default() -> Self {
        Self {
            at_login: false,
            with_greeting: true,
            with_agent: true,
        }
    }
}
