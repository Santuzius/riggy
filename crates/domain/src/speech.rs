//! What Riggy says and how it sounds.

use serde::{Deserialize, Serialize};

use crate::agent::AgentId;
use crate::language::Language;

/// A text as the speech server gets it.
#[derive(Clone, Debug, PartialEq)]
pub struct Utterance {
    pub text: String,
    pub language: Language,
    /// A voice of the server.
    pub voice: String,
}

/// How the sound of a text is played.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delivery {
    /// How many times as fast as it was made.
    pub tempo: f32,
    pub effect: VoiceEffect,
    /// How much the effect changes the voice; 1 is the usual.
    pub strength: f32,
    /// The background noise of the effect, from 0 (none) to 1.
    pub noise: f32,
}

/// What the voice sounds as if it came from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VoiceEffect {
    /// The voice as it is.
    #[default]
    None,
    /// An old valve radio.
    Radio,
    /// The same with more distortion.
    RadioStrong,
    /// A small loudspeaker in a metal body.
    Tinny,
    /// A digital ship's radio.
    Intercom,
    /// A clear voice in a faint, very short room.
    Hologram,
}

/// The text Riggy is saying, as it was written.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spoken {
    /// Nobody for a text from the command line.
    pub agent: Option<AgentId>,
    pub text: String,
}

/// The number of frequency bands in a [`Loudness`].
pub const BANDS: usize = 8;

/// How loud Riggy is at one moment, from 0 (silent) to 1 (as loud as the voice gets).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Loudness {
    /// When it is heard, in milliseconds since 1970. It arrives a little earlier, so a view can wait for the moment.
    pub at: u64,
    pub level: f32,
    /// From low to high, each covering the same musical interval between 100 Hz and 8 kHz.
    pub bands: [f32; BANDS],
}

/// How the speech server is doing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServerState {
    Off,
    Starting,
    Ready,
    /// It does not run, and why.
    Failed(String),
}

/// The files of the voice model on this computer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VoiceFiles {
    /// So many bytes have to be downloaded.
    Missing(u64),
    /// So many bytes of the whole are here. Once all are, they are checked.
    Coming {
        here: u64,
        whole: u64,
    },
    Present,
    /// The download has ended, and why.
    Failed(String),
}
