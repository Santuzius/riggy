//! How Riggy speaks: voices, their models and effects, and the user's word lists.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::within;
use crate::agent_programs::AgentProgram;
use crate::language::Language;
use crate::speech::{Delivery, ServerState, VoiceEffect};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SpeechSettings {
    pub on: bool,
    #[serde(flatten)]
    pub voice: VoiceSettings,
    /// Seconds of silence between two texts.
    pub pause: f32,
    /// What other programs play gets quieter while Riggy speaks.
    pub dim_others: bool,
    /// By how much, from 0 (not at all) to 1 (silent), as if their volume were turned down by this share.
    pub dimming: f32,
    /// Whether that includes the programs the user is in a call with.
    pub dim_calls: bool,
    /// The languages agents may speak.
    pub languages: Vec<Language>,
    /// Whether the word list that comes with Riggy counts, too. The user's own words win over it.
    pub default_words: bool,
    /// The address of a running speech server; empty for Riggy's own.
    pub server: String,
    /// What Riggy's own server speaks with.
    pub model: VoiceModel,
    /// The folder with the files of the model; empty for Riggy's own.
    pub model_folder: String,
}

impl Default for SpeechSettings {
    fn default() -> Self {
        Self {
            on: true,
            voice: VoiceSettings::default(),
            pause: 3.0,
            dim_others: true,
            dimming: 0.4,
            dim_calls: false,
            languages: vec![Language::English, Language::German],
            default_words: true,
            server: String::new(),
            model: VoiceModel::Large,
            model_folder: String::new(),
        }
    }
}

/// How much quieter other programs are to be.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dimming {
    /// From 0 (as loud as ever) to 1 (silent).
    pub strength: f32,
    /// Whether calls get quieter, too.
    pub calls: bool,
}

/// How much each voice effect changes the voice; 1 is the usual.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectStrength {
    pub radio: f32,
    pub radio_strong: f32,
    pub tinny: f32,
    pub intercom: f32,
    pub hologram: f32,
}

impl Default for EffectStrength {
    fn default() -> Self {
        Self {
            radio: 1.0,
            radio_strong: 1.0,
            tinny: 1.0,
            intercom: 1.0,
            hologram: 1.0,
        }
    }
}

impl EffectStrength {
    pub const LIMITS: (f32, f32) = (0.25, 1.5);

    /// The strength of this effect; none for the plain voice.
    pub fn of(&mut self, effect: VoiceEffect) -> Option<&mut f32> {
        match effect {
            VoiceEffect::None => None,
            VoiceEffect::Radio => Some(&mut self.radio),
            VoiceEffect::RadioStrong => Some(&mut self.radio_strong),
            VoiceEffect::Tinny => Some(&mut self.tinny),
            VoiceEffect::Intercom => Some(&mut self.intercom),
            VoiceEffect::Hologram => Some(&mut self.hologram),
        }
    }

    pub(super) fn all(&mut self) -> [&mut f32; 5] {
        [
            &mut self.radio,
            &mut self.radio_strong,
            &mut self.tinny,
            &mut self.intercom,
            &mut self.hologram,
        ]
    }
}

/// How strong the background noise of the voice effects is, from 0 (none) to 1. Those that share one are the same device.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectNoise {
    pub radio: f32,
    pub intercom: f32,
}

impl Default for EffectNoise {
    fn default() -> Self {
        Self {
            radio: 0.3,
            intercom: 0.6,
        }
    }
}

impl EffectNoise {
    /// The noise of this effect; none for one that has no noise.
    pub fn of(&mut self, effect: VoiceEffect) -> Option<&mut f32> {
        match effect {
            VoiceEffect::None | VoiceEffect::Tinny | VoiceEffect::Hologram => None,
            VoiceEffect::Radio | VoiceEffect::RadioStrong => Some(&mut self.radio),
            VoiceEffect::Intercom => Some(&mut self.intercom),
        }
    }
}

/// The voice and the way Riggy plays it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    /// A voice of the speech server.
    #[serde(rename = "voice")]
    pub name: String,
    /// 1 is as fast as the server speaks.
    pub tempo: f32,
    pub effect: VoiceEffect,
    pub strength: EffectStrength,
    pub noise: EffectNoise,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            name: "serena".into(),
            tempo: 1.25,
            effect: VoiceEffect::None,
            strength: EffectStrength::default(),
            noise: EffectNoise::default(),
        }
    }
}

impl VoiceSettings {
    /// The voice that this agent's Riggy has at first.
    pub fn usual(agent: AgentProgram) -> Self {
        let (name, effect) = match agent {
            AgentProgram::ClaudeCode => ("serena", VoiceEffect::Tinny),
            AgentProgram::Codex => ("dylan", VoiceEffect::Intercom),
            AgentProgram::OpenCode => ("eric", VoiceEffect::Radio),
            AgentProgram::Antigravity => ("sohee", VoiceEffect::Intercom),
        };
        Self {
            name: name.into(),
            effect,
            strength: EffectStrength {
                tinny: 0.75,
                ..EffectStrength::default()
            },
            noise: EffectNoise {
                intercom: 0.45,
                ..EffectNoise::default()
            },
            ..Self::default()
        }
    }

    pub fn delivery(&self) -> Delivery {
        let (mut strength, mut noise) = (self.strength, self.noise);
        Delivery {
            tempo: self.tempo,
            effect: self.effect,
            strength: strength.of(self.effect).map_or(1.0, |strength| *strength),
            noise: noise.of(self.effect).map_or(0.0, |noise| *noise),
        }
    }

    pub(super) fn make_usable(&mut self) {
        let default = Self::default();
        self.tempo = within(self.tempo, (0.5, 3.0), default.tempo);
        self.noise.radio = within(self.noise.radio, (0.0, 1.0), default.noise.radio);
        self.noise.intercom = within(self.noise.intercom, (0.0, 1.0), default.noise.intercom);
        for strength in self.strength.all() {
            *strength = within(*strength, EffectStrength::LIMITS, 1.0);
        }
    }
}

impl SpeechSettings {
    /// How much quieter other programs get while Riggy speaks; none if they stay as they are.
    pub fn dimming(&self) -> Option<Dimming> {
        (self.dim_others && self.dimming > 0.0).then_some(Dimming {
            strength: self.dimming,
            calls: self.dim_calls,
        })
    }

    /// Whether texts are heard, with the speech server in this state. One that still starts speaks them later.
    pub fn have_voice(&self, server: &ServerState) -> bool {
        self.on && !matches!(server, ServerState::Failed(_))
    }
}

/// How finely the voice model is stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VoiceModel {
    /// With 8 bits per number.
    Large,
    /// With 4 bits: less to download and less graphics memory, a little less clear.
    Small,
}

/// How words are pronounced: per language the word as it is written and as it is spoken.
pub type Words = BTreeMap<Language, BTreeMap<String, String>>;

/// How one word is pronounced from now on; none to forget it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordChange {
    pub language: Language,
    pub written: String,
    pub spoken: Option<String>,
}
