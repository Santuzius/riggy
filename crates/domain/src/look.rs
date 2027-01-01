//! What can be chosen about Riggy's looks and movements. The names of colours and lights are those of the settings in Blender and in Godot's shaders.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::agent_programs::AgentProgram;

/// A colour as on web pages, written `#RRGGBB`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Rgb(pub u32);

impl Rgb {
    /// Red, green and blue from 0 to 1.
    pub fn channels(self) -> [f32; 3] {
        let [_, channels @ ..] = self.0.to_be_bytes();
        channels.map(|channel| f32::from(channel) / 255.0)
    }

    /// The colour with these parts of red, green and blue from 0 to 1.
    pub fn of(channels: [f32; 3]) -> Self {
        let [r, g, b] = channels.map(|channel| (channel.clamp(0.0, 1.0) * 255.0).round() as u8);
        Self(u32::from_be_bytes([0, r, g, b]))
    }
}

impl fmt::Display for Rgb {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "#{:06X}", self.0)
    }
}

impl From<Rgb> for String {
    fn from(colour: Rgb) -> Self {
        colour.to_string()
    }
}

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.strip_prefix('#')
            .filter(|digits| digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_hexdigit()))
            .and_then(|digits| u32::from_str_radix(digits, 16).ok())
            .map(Self)
            .ok_or_else(|| format!("{text:?} is no colour like \"#F67400\""))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    /// The hologram, the lights on the body and the camera's focus scale.
    pub holo_color: Rgb,
    pub paint_primary: Rgb,
    pub paint_secondary: Rgb,
    pub lid_color: Rgb,
    pub nozzle_color: Rgb,
    /// Eyelid arrows, the fixed focus index, stickers, the valve and nozzle details.
    pub marking_color: Rgb,
    pub stripe_color: Rgb,
    pub stripe_dark_color: Rgb,
    /// 1 is as bright as designed.
    pub holo_strength: f32,
    pub body_light_strength: f32,
    /// Eyelids without arrows.
    pub arrows_plain: bool,
    pub stripes_plain: bool,
    pub nozzles_plain: bool,
    /// How strongly it moves while it stays where it is; 1 is as designed.
    pub movement: f32,
}

impl Look {
    /// The strongest movement.
    pub const MOST_MOVEMENT: f32 = 1.5;
}

impl Default for Look {
    fn default() -> Self {
        let (black, dark, yellow) = (Rgb(0x0C0C0C), Rgb(0x212121), Rgb(0xFA9708));
        Self {
            holo_color: Rgb(0xF67400),
            paint_primary: dark,
            paint_secondary: Rgb(0x763613),
            lid_color: dark,
            nozzle_color: black,
            marking_color: yellow,
            stripe_color: yellow,
            stripe_dark_color: black,
            holo_strength: 1.0,
            body_light_strength: 1.0,
            arrows_plain: false,
            stripes_plain: false,
            nozzles_plain: false,
            movement: 0.7,
        }
    }
}

/// In which colours the Riggy of one agent differs from the first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentColours {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holo_color: Option<Rgb>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paint_secondary: Option<Rgb>,
}

impl AgentColours {
    /// Those of the agent's logo; none for the first Riggy.
    pub fn usual(agent: AgentProgram) -> Self {
        let colours = |hologram, paint| Self {
            holo_color: Some(Rgb(hologram)),
            paint_secondary: Some(Rgb(paint)),
        };
        match agent {
            AgentProgram::ClaudeCode => Self::default(),
            // The hologram has the average colour of the cloud.
            AgentProgram::Codex => colours(0x717EFD, 0xFFFFFF),
            AgentProgram::OpenCode => colours(0xFFFFFF, 0x4B4646),
            // Green and blue from the [Antigravity mark](https://antigravity.google/favicon.svg).
            AgentProgram::Antigravity => colours(0x00B95C, 0x3186FF),
        }
    }

    /// These colours, and `others` where there are none.
    pub fn or(&self, others: &Self) -> Self {
        Self {
            holo_color: self.holo_color.or(others.holo_color),
            paint_secondary: self.paint_secondary.or(others.paint_secondary),
        }
    }

    pub fn put_on(&self, mut look: Look) -> Look {
        look.holo_color = self.holo_color.unwrap_or(look.holo_color);
        look.paint_secondary = self.paint_secondary.unwrap_or(look.paint_secondary);
        look
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_survives_its_channels() {
        for colour in [0x000000, 0xF67400, 0x212121, 0xFFFFFF, 0x0180FE] {
            assert_eq!(Rgb::of(Rgb(colour).channels()), Rgb(colour));
        }
    }

    #[test]
    fn colours_are_written_as_on_web_pages() {
        let written = serde_json::to_string(&Look::default()).unwrap();
        assert!(written.contains(r##""holo_color":"#F67400""##));
        assert_eq!(
            serde_json::from_str::<Look>(&written).unwrap(),
            Look::default()
        );
        for wrong in ["F67400", "#F674", "#F6740G", "orange", "#+67400"] {
            assert!(Rgb::try_from(wrong.to_owned()).is_err(), "{wrong}");
        }
    }
}
