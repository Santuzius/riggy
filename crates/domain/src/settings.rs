//! What the user can choose, with the defaults of a fresh Riggy.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::language::Language;
use crate::look::Look;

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
        let mascot = &mut self.view.mascot;
        mascot.size = mascot
            .size
            .clamp(MascotSettings::SIZES.0, MascotSettings::SIZES.1);
        if !mascot.turn.is_finite() {
            mascot.turn = MascotSettings::default().turn;
        }
        mascot.tilt = if mascot.tilt.is_finite() {
            mascot
                .tilt
                .clamp(-MascotSettings::TILT_LIMIT, MascotSettings::TILT_LIMIT)
        } else {
            MascotSettings::default().tilt
        };
        mascot.flight_time = if mascot.flight_time.is_finite() {
            let (shortest, longest) = MascotSettings::FLIGHT_TIMES;
            mascot.flight_time.clamp(shortest, longest)
        } else {
            MascotSettings::default().flight_time
        };
        let (lowest, highest) = RoomSettings::HEIGHTS;
        let room = &mut self.view.room;
        room.wide_height = room.wide_height.clamp(lowest, highest);
        room.tall_height = room.tall_height.clamp(lowest, highest);
        let look = &mut self.view.look;
        for strength in [&mut look.holo_strength, &mut look.body_light_strength] {
            *strength = if strength.is_finite() {
                strength.clamp(0.0, 5.0)
            } else {
                1.0
            };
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
    pub mascot: MascotSettings,
    pub room: RoomSettings,
    pub look: Look,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            shown: View::Mascot,
            click_through: true,
            mascot: MascotSettings::default(),
            room: RoomSettings::default(),
            look: Look::default(),
        }
    }
}

impl ViewSettings {
    /// What the view has to be started with; none while nothing is shown.
    pub fn stage(&self) -> Option<Stage> {
        match self.shown {
            View::Off => None,
            View::Mascot => Some(Stage {
                in_room: false,
                card: self.mascot.card,
            }),
            View::RoomWide | View::RoomTall => Some(Stage {
                in_room: true,
                card: GraphicsCard::Strongest,
            }),
        }
    }
}

/// What a running view cannot change: whether its window shows the desktop's mascot or a room, and the graphics card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stage {
    pub in_room: bool,
    pub card: GraphicsCard,
}

/// Riggy on the desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MascotSettings {
    /// Width and height of its window in pixels.
    pub size: u32,
    /// How far it is turned to its left, in degrees. Together with `tilt` the direction in which it looks at the user.
    pub turn: f32,
    /// How far it is turned down, in degrees.
    pub tilt: f32,
    /// How many seconds it needs to catch up with the mouse that drags it.
    pub flight_time: f32,
    pub card: GraphicsCard,
    /// Where the user has put it, one place per screen and the latest first. Empty for the bottom right corner.
    pub places: Vec<Place>,
}

impl MascotSettings {
    /// The smallest and the largest size.
    pub const SIZES: (u32, u32) = (120, 2000);
    /// How far it can be turned up and down, in degrees.
    pub const TILT_LIMIT: f32 = 90.0;
    /// The shortest and the longest flight time.
    pub const FLIGHT_TIMES: (f32, f32) = (0.1, 5.0);
}

impl Default for MascotSettings {
    fn default() -> Self {
        Self {
            size: 420,
            turn: -18.0,
            tilt: 0.0,
            flight_time: 0.8,
            card: GraphicsCard::PowerSaving,
            places: Vec::new(),
        }
    }
}

/// The window of the room. Its format is fixed, so one number says how large it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomSettings {
    /// The height of the 16:9 window in pixels.
    pub wide_height: u32,
    /// The height of the 9:16 window in pixels.
    pub tall_height: u32,
}

impl RoomSettings {
    /// The smallest and the largest height.
    pub const HEIGHTS: (u32, u32) = (240, 4320);
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            wide_height: 720,
            tall_height: 960,
        }
    }
}

/// The middle of the mascot, seen from the bottom right corner of the area that panels leave free.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    /// The name of the screen, such as "eDP-1".
    pub screen: String,
    pub from_right: i32,
    pub from_bottom: i32,
}

/// Which card draws, on computers with several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GraphicsCard {
    PowerSaving,
    Strongest,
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

impl View {
    pub fn is_room(self) -> bool {
        matches!(self, Self::RoomWide | Self::RoomTall)
    }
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
