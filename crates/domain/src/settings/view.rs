//! What the user sees: where, in which colours, and by which agent.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::mascot::{MascotPlace, MascotSettings};
use crate::agent_programs::AgentProgram;
use crate::look::{AgentColours, CommonLook, Look};
use crate::screens::Scheme;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ViewSettings {
    pub shown: View,
    /// Which Riggies the user hid in their tray menus.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub hidden: BTreeSet<AgentProgram>,
    /// Clicks on the mascot go to the window underneath.
    pub click_through: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub agent_click_through: BTreeMap<AgentProgram, bool>,
    /// Those of the bubbles and the settings.
    pub colors: Colours,
    pub mascot: MascotSettings,
    /// Where the mascots stand, how large they are and how they are turned, if the user has changed it.
    pub agent_places: BTreeMap<AgentProgram, MascotPlace>,
    /// The colours that the user has chosen for them.
    pub agent_colors: BTreeMap<AgentProgram, AgentColours>,
    pub look: CommonLook,
}

impl Default for ViewSettings {
    fn default() -> Self {
        Self {
            shown: View::Mascot,
            hidden: BTreeSet::new(),
            click_through: true,
            agent_click_through: BTreeMap::new(),
            colors: Colours::System,
            mascot: MascotSettings::default(),
            agent_places: BTreeMap::new(),
            agent_colors: BTreeMap::new(),
            look: CommonLook::default(),
        }
    }
}

impl ViewSettings {
    /// Where this Riggy is shown according to the user's settings.
    pub fn shown_for(&self, agent: AgentProgram) -> View {
        if self.hidden.contains(&agent) {
            View::Off
        } else {
            self.shown
        }
    }

    /// A choice in the settings page applies to every Riggy.
    pub fn show_all(&mut self, shown: View) {
        self.shown = shown;
        self.hidden.clear();
    }

    /// Shows or hides just this Riggy.
    pub fn show_for(&mut self, agent: AgentProgram, shown: View) {
        if shown == View::Off {
            self.hidden.insert(agent);
            return;
        }
        if self.shown == View::Off {
            self.hidden.extend(AgentProgram::ALL);
        }
        self.shown = shown;
        self.hidden.remove(&agent);
    }

    pub fn click_through_for(&self, agent: AgentProgram) -> bool {
        self.agent_click_through
            .get(&agent)
            .copied()
            .unwrap_or(self.click_through)
    }

    pub fn set_click_through(&mut self, on: bool) {
        self.click_through = on;
        self.agent_click_through.clear();
    }

    pub fn toggle_click_through_for(&mut self, agent: AgentProgram) {
        self.agent_click_through
            .insert(agent, !self.click_through_for(agent));
    }

    /// How this agent's Riggy looks.
    pub fn look_of(&self, agent: AgentProgram) -> Look {
        let chosen = self.agent_colors.get(&agent).cloned().unwrap_or_default();
        chosen.put_on(agent, self.look.clone())
    }

    /// Where the mascot of this agent stands, how large it is and how it is turned.
    pub fn place_of(&self, agent: AgentProgram) -> MascotPlace {
        self.agent_places.get(&agent).cloned().unwrap_or_default()
    }
}

/// Which colours everything has that is there to be read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Colours {
    /// Those of the desktop.
    System,
    Light,
    Dark,
}

impl Colours {
    /// The colours on a desktop with these; dark ones if it does not say.
    pub fn scheme(self, desktop: Option<Scheme>) -> Scheme {
        match self {
            Self::System => desktop.unwrap_or(Scheme::Dark),
            Self::Light => Scheme::Light,
            Self::Dark => Scheme::Dark,
        }
    }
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
    #[serde(alias = "window", alias = "room-wide", alias = "room-tall")]
    Mascot,
}
