//! How the mascots behave, and where each of them stands.

use serde::{Deserialize, Serialize};

use super::view::GraphicsCard;
use super::{bubbles, within};

/// What all mascots on the desktop have in common.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MascotSettings {
    /// How many seconds it needs to catch up with the mouse that drags it.
    pub flight_time: f32,
    pub card: GraphicsCard,
    /// It gets light in the colours of what is next to it on the screen, where the desktop tells them.
    pub desktop_light: bool,
    /// It looks at the mouse pointer while that is near and it has nothing else to do, where the desktop tells the place.
    pub look_at_pointer: bool,
    /// How far the pointer may be from its middle for that, in its own widths.
    pub pointer_distance: f32,
    /// How fast it turns to the pointer then; 1 is as designed.
    pub pointer_speed: f32,
    /// When a text bubble shows for a while what an agent has said.
    #[serde(deserialize_with = "bubbles")]
    pub bubbles: Bubbles,
    /// The size of its letters in pixels.
    pub bubble_text: u32,
}

impl MascotSettings {
    /// The smallest and the largest letters in its bubble.
    pub const BUBBLE_TEXTS: (u32, u32) = (12, 36);

    /// The shortest and the longest flight time.
    pub const FLIGHT_TIMES: (f32, f32) = (0.1, 5.0);

    /// The shortest and the longest distance of the pointer.
    pub const POINTER_DISTANCES: (f32, f32) = (0.25, 3.0);

    /// The slowest and the fastest turn to the pointer.
    pub const POINTER_SPEEDS: (f32, f32) = (0.25, 2.0);
}

impl Default for MascotSettings {
    fn default() -> Self {
        Self {
            flight_time: 0.8,
            card: GraphicsCard::PowerSaving,
            desktop_light: false,
            look_at_pointer: true,
            pointer_distance: 0.75,
            pointer_speed: 1.0,
            bubbles: Bubbles::Always,
            bubble_text: 17,
        }
    }
}

/// What the user can change by handling one mascot on the desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MascotPlace {
    /// Width and height of its window in pixels.
    pub size: u32,
    /// How far it is turned to its left, in degrees. Together with `tilt` the direction in which it looks at the user.
    pub turn: f32,
    /// How far it is turned down, in degrees.
    pub tilt: f32,
    /// Where the user has put it, one place per screen and the latest first. Empty for the bottom right corner, or beside the mascots of the agents before it.
    pub places: Vec<Place>,
}

impl MascotPlace {
    /// The smallest and the largest size.
    pub const SIZES: (u32, u32) = (120, 2000);

    /// The size in a new Riggy, with which several of them leave most of the screen free.
    pub const FIRST_SIZE: u32 = 340;

    /// How far it can be turned up and down, in degrees.
    pub const TILT_LIMIT: f32 = 90.0;

    /// Its usual place and direction, in the size it has.
    pub fn sent_home(&self) -> Self {
        Self {
            size: self.size,
            ..Self::default()
        }
    }

    pub(super) fn make_usable(&mut self) {
        let usual = Self::default();
        let (smallest, largest) = Self::SIZES;
        self.size = self.size.clamp(smallest, largest);
        if !self.turn.is_finite() {
            self.turn = usual.turn;
        }
        let limit = Self::TILT_LIMIT;
        self.tilt = within(self.tilt, (-limit, limit), usual.tilt);
    }
}

impl Default for MascotPlace {
    fn default() -> Self {
        Self {
            size: 420,
            turn: -18.0,
            tilt: 0.0,
            places: Vec::new(),
        }
    }
}

/// When there are text bubbles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Bubbles {
    Always,
    /// Only while no voice is heard.
    WithoutVoice,
    Never,
}

impl Bubbles {
    pub fn are_shown(self, has_voice: bool) -> bool {
        match self {
            Self::Always => true,
            Self::WithoutVoice => !has_voice,
            Self::Never => false,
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
