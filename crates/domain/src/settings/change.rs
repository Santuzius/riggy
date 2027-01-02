//! Changes of single parts, as the settings window and the tray ask for them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::agents::AgentSettings;
use super::mascot::{MascotPlace, MascotSettings};
use super::speech::{SpeechSettings, VoiceSettings};
use super::view::{Colours, View};
use super::{BrowserSettings, ServerSettings, Settings, StartSettings};
use crate::agent_programs::AgentProgram;
use crate::history::MessageSettings;
use crate::look::{AgentColours, CommonLook};
use crate::reading::ReadingSettings;
use crate::rules::RulesSettings;
use crate::search::SearchSettings;
use crate::skills::SkillSettings;
use crate::vpn::VpnSettings;

/// One part of the settings as the user wants it from now on. Parts that nobody has touched are left out, so that two windows do not undo each other's changes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    SetUp(bool),
    Servers(ServerSettings),
    Speech(SpeechSettings),
    AgentVoice {
        agent: AgentProgram,
        voice: Option<VoiceSettings>,
    },
    Agents(AgentSettings),
    Rules(RulesSettings),
    Skills(SkillSettings),
    Messages(MessageSettings),
    Shown(View),
    ClickThrough(bool),
    Colours(Colours),
    Mascot(MascotSettings),
    AgentPlace {
        agent: AgentProgram,
        place: Option<MascotPlace>,
    },
    AgentColours {
        agent: AgentProgram,
        colours: Option<AgentColours>,
    },
    Look(CommonLook),
    Start(StartSettings),
    Search(SearchSettings),
    Reading(ReadingSettings),
    Browser(BrowserSettings),
    Vpn(VpnSettings),
    SignedIn(BTreeMap<String, String>),
}

impl Change {
    pub fn apply(self, settings: &mut Settings) {
        let view = &mut settings.view;
        match self {
            Self::SetUp(done) => settings.set_up = done,
            Self::Servers(servers) => settings.servers = servers,
            Self::Speech(speech) => settings.speech = speech,
            Self::AgentVoice { agent, voice } => keep(&mut settings.agent_voices, agent, voice),
            Self::Agents(agents) => settings.agents = agents,
            Self::Rules(rules) => settings.rules = rules,
            Self::Skills(skills) => settings.skills = skills,
            Self::Messages(messages) => settings.messages = messages,
            Self::Shown(shown) => view.show_all(shown),
            Self::ClickThrough(on) => view.set_click_through(on),
            Self::Colours(colours) => view.colors = colours,
            Self::Mascot(mascot) => view.mascot = mascot,
            Self::AgentPlace { agent, place } => keep(&mut view.agent_places, agent, place),
            Self::AgentColours { agent, colours } => {
                keep(&mut view.agent_colors, agent, colours);
            }
            Self::Look(look) => view.look = look,
            Self::Start(start) => settings.start = start,
            Self::Search(search) => settings.search = search,
            Self::Reading(reading) => settings.reading = reading,
            Self::Browser(browser) => settings.browser = browser,
            Self::Vpn(vpn) => {
                settings.vpn.files = vpn.files;
                settings.vpn.usage = vpn.usage;
            }
            Self::SignedIn(sites) => settings.vpn.signed_in = sites,
        }
    }
}

/// What the user has chosen for this agent from now on; none for the usual.
fn keep<T>(all: &mut BTreeMap<AgentProgram, T>, agent: AgentProgram, chosen: Option<T>) {
    match chosen {
        Some(chosen) => drop(all.insert(agent, chosen)),
        None => drop(all.remove(&agent)),
    }
}

impl Settings {
    /// What turns `before` into these settings.
    pub fn changes_since(&self, before: &Self) -> Vec<Change> {
        fn part<T: Clone + PartialEq>(
            now: &T,
            before: &T,
            change: fn(T) -> Change,
        ) -> Option<Change> {
            (now != before).then(|| change(now.clone()))
        }
        let (view, view_before) = (&self.view, &before.view);
        let changes = [
            part(&self.set_up, &before.set_up, Change::SetUp),
            part(&self.servers, &before.servers, Change::Servers),
            part(&self.speech, &before.speech, Change::Speech),
            part(&self.agents, &before.agents, Change::Agents),
            part(&self.rules, &before.rules, Change::Rules),
            part(&self.skills, &before.skills, Change::Skills),
            part(&self.messages, &before.messages, Change::Messages),
            part(&view.shown, &view_before.shown, Change::Shown),
            part(
                &view.click_through,
                &view_before.click_through,
                Change::ClickThrough,
            ),
            part(&view.colors, &view_before.colors, Change::Colours),
            part(&view.mascot, &view_before.mascot, Change::Mascot),
            part(&view.look, &view_before.look, Change::Look),
            part(&self.start, &before.start, Change::Start),
            part(&self.search, &before.search, Change::Search),
            part(&self.reading, &before.reading, Change::Reading),
            part(&self.browser, &before.browser, Change::Browser),
            (self.vpn.files != before.vpn.files || self.vpn.usage != before.vpn.usage).then(|| {
                Change::Vpn(VpnSettings {
                    signed_in: BTreeMap::new(),
                    ..self.vpn.clone()
                })
            }),
            part(&self.vpn.signed_in, &before.vpn.signed_in, Change::SignedIn),
        ];
        let own = AgentProgram::ALL.into_iter().flat_map(|agent| {
            let voice = self.agent_voices.get(&agent);
            let place = view.agent_places.get(&agent);
            let colours = view.agent_colors.get(&agent);
            [
                (voice != before.agent_voices.get(&agent)).then(|| Change::AgentVoice {
                    agent,
                    voice: voice.cloned(),
                }),
                (place != view_before.agent_places.get(&agent)).then(|| Change::AgentPlace {
                    agent,
                    place: place.cloned(),
                }),
                (colours != view_before.agent_colors.get(&agent)).then(|| Change::AgentColours {
                    agent,
                    colours: colours.cloned(),
                }),
            ]
        });
        changes.into_iter().chain(own).flatten().collect()
    }
}
