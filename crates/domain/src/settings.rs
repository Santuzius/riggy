//! What the user can choose, with the defaults of a fresh Riggy.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::language::Language;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub speech: SpeechSettings,
    pub agents: AgentSettings,
    pub view: ViewSettings,
    pub start: StartSettings,
}

impl Settings {
    /// These settings with everything that cannot work replaced: the user may write anything into the file.
    pub fn usable(mut self) -> Self {
        let default = SpeechSettings::default();
        let speech = &mut self.speech;
        speech.tempo = if speech.tempo.is_finite() {
            speech.tempo.clamp(0.5, 3.0)
        } else {
            default.tempo
        };
        speech.pause = if speech.pause.is_finite() {
            speech.pause.clamp(0.0, 60.0)
        } else {
            default.pause
        };
        if speech.languages.is_empty() {
            speech.languages = default.languages;
        }
        self
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    pub on: bool,
    /// A voice of the speech server.
    pub voice: String,
    /// 1 is as fast as the server speaks.
    pub tempo: f32,
    /// Seconds of silence between two texts.
    pub pause: f32,
    /// The languages agents may speak.
    pub languages: Vec<Language>,
    /// The address of a running speech server; empty for Riggy's own.
    pub server: String,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            on: true,
            voice: "serena".into(),
            tempo: 1.25,
            pause: 3.0,
            languages: vec![Language::English, Language::German],
            server: String::new(),
        }
    }
}

/// What Riggy tells the agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// When and how to speak; off for users who write their own instructions.
    pub instructions: bool,
    /// To name another thinking level when the kind of work changes.
    pub suggest_thinking: bool,
    pub compacting: Compacting,
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            instructions: true,
            suggest_thinking: true,
            compacting: Compacting::Suggest,
        }
    }
}

/// What an agent does when a good moment has come to compact its context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Compacting {
    Off,
    /// It tells the user.
    Suggest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    pub shown: View,
    /// Clicks on the mascot go to the window underneath.
    pub click_through: bool,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            shown: View::Mascot,
            click_through: true,
        }
    }
}

/// Where Riggy is seen.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum View {
    Off,
    /// On the desktop.
    Mascot,
    /// In the room, 16:9.
    RoomWide,
    /// In the room, 9:16.
    RoomTall,
}

/// When Riggy starts by itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartSettings {
    pub at_login: bool,
    /// Together with the first agent.
    pub with_agent: bool,
}

impl Default for StartSettings {
    fn default() -> Self {
        Self {
            at_login: false,
            with_agent: true,
        }
    }
}

/// How words are pronounced: per language the word as it is written and as it is spoken.
pub type Words = BTreeMap<Language, BTreeMap<String, String>>;
