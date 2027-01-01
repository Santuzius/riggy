//! What the user can choose, with the defaults of a fresh Riggy.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Deserializer, Serialize};

use crate::agent_programs::AgentProgram;
use crate::language::Language;
use crate::look::{AgentColours, Look};
use crate::reading::ReadingSettings;
use crate::rules::RulesSettings;
use crate::screens::Scheme;
use crate::search::SearchSettings;
use crate::skills::SkillSettings;
use crate::speech::{Delivery, ServerState, VoiceEffect};
use crate::vpn::VpnSettings;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The user has been through the setup. A file from before there was one counts as that.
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
    /// Those of a new Riggy: every feature is off until the user has chosen it. What is missing in a file has the defaults instead, so that an update keeps what was in use.
    pub fn fresh() -> Self {
        let mut settings = Self {
            servers: ServerSettings {
                speaking: false,
                browsing: false,
                searching: false,
                library: false,
                delegating: false,
            },
            ..Self::default()
        };
        settings.speech.on = false;
        settings.view.shown = View::Off;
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
        let (smallest, largest) = MascotSettings::SIZES;
        mascot.size = mascot.size.clamp(smallest, largest);
        let (smallest, largest) = MascotSettings::BUBBLE_TEXTS;
        mascot.bubble_text = mascot.bubble_text.clamp(smallest, largest);
        usable_direction(&mut mascot.turn, &mut mascot.tilt);
        let times = MascotSettings::FLIGHT_TIMES;
        mascot.flight_time = within(mascot.flight_time, times, usual.flight_time);
        let distances = MascotSettings::POINTER_DISTANCES;
        mascot.pointer_distance =
            within(mascot.pointer_distance, distances, usual.pointer_distance);
        let speeds = MascotSettings::POINTER_SPEEDS;
        mascot.pointer_speed = within(mascot.pointer_speed, speeds, usual.pointer_speed);

        let (smallest, largest) = MascotSettings::SIZES;
        for place in self.view.agent_places.values_mut() {
            place.size = place.size.clamp(smallest, largest);
            usable_direction(&mut place.turn, &mut place.tilt);
        }

        let (smallest, largest) = RoomSettings::SIDES;
        let room = &mut self.view.room;
        room.width = room.width.clamp(smallest, largest);
        room.height = room.height.clamp(smallest, largest);

        let look = &mut self.view.look;
        look.holo_strength = within(look.holo_strength, (0.0, 5.0), 1.0);
        look.body_light_strength = within(look.body_light_strength, (0.0, 5.0), 1.0);
        let movements = (0.0, Look::MOST_MOVEMENT);
        look.movement = within(look.movement, movements, Look::default().movement);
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

fn usable_direction(turn: &mut f32, tilt: &mut f32) {
    let usual = MascotSettings::default();
    if !turn.is_finite() {
        *turn = usual.turn;
    }
    let limit = MascotSettings::TILT_LIMIT;
    *tilt = within(*tilt, (-limit, limit), usual.tilt);
}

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
    Room(RoomSettings),
    Look(Look),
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
            Self::Shown(shown) => view.show_all(shown),
            Self::ClickThrough(on) => view.set_click_through(on),
            Self::Colours(colours) => view.colors = colours,
            Self::Mascot(mascot) => view.mascot = mascot,
            Self::AgentPlace { agent, place } => keep(&mut view.agent_places, agent, place),
            Self::AgentColours { agent, colours } => {
                keep(&mut view.agent_colors, agent, colours);
            }
            Self::Room(room) => view.room = room,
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
    /// Whether the main server tells agents to do anything.
    pub fn has_instructions(&self) -> bool {
        let agents = &self.agents;
        let suggestions = [agents.thinking, agents.compacting];
        agents.instructions
            || self.start.with_greeting
            || suggestions.iter().any(|&choice| choice != Suggestions::Off)
    }

    /// Whether any agent gets skills from Riggy.
    pub fn hand_out_skills(&self) -> bool {
        self.servers.library || self.rules.are_kept()
    }

    /// Whether the user can read what an agent says where Riggy is shown: on a monitor of the room, or in a bubble while the speech server is in this state.
    pub fn show_texts(&self, server: &ServerState) -> bool {
        match self.view.shown {
            View::Off => false,
            View::Mascot => {
                let has_voice = self.speech.have_voice(server);
                self.view.mascot.bubbles.are_shown(has_voice)
            }
            View::Window => true,
        }
    }

    /// The agent's own voice, or the default voice if it has no settings of its own.
    pub fn voice(&self, agent: Option<AgentProgram>) -> &VoiceSettings {
        agent
            .and_then(|agent| self.agent_voices.get(&agent))
            .unwrap_or(&self.speech.voice)
    }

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
            part(&view.shown, &view_before.shown, Change::Shown),
            part(
                &view.click_through,
                &view_before.click_through,
                Change::ClickThrough,
            ),
            part(&view.colors, &view_before.colors, Change::Colours),
            part(&view.mascot, &view_before.mascot, Change::Mascot),
            part(&view.room, &view_before.room, Change::Room),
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

    fn all(&mut self) -> [&mut f32; 5] {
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
    pub fn delivery(&self) -> Delivery {
        let (mut strength, mut noise) = (self.strength, self.noise);
        Delivery {
            tempo: self.tempo,
            effect: self.effect,
            strength: strength.of(self.effect).map_or(1.0, |strength| *strength),
            noise: noise.of(self.effect).map_or(0.0, |noise| *noise),
        }
    }

    fn make_usable(&mut self) {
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
        }
    }
}

/// What Riggy tells the agents.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// When and how to speak; off for users who write their own instructions.
    pub instructions: bool,
    /// To speak the messages between the first and the final one as well.
    pub speak_while_working: bool,
    /// To name another thinking level when the kind of work changes.
    #[serde(alias = "suggest_thinking", deserialize_with = "thinking")]
    pub thinking: Suggestions,
    /// To say when a good moment has come to compact the context.
    pub compacting: Suggestions,
    /// The agent that may hand tasks to the others.
    pub employer: AgentProgram,
    /// Whether the employer waits while an employee works, so that the user can follow.
    pub linear: bool,
}

/// What an agent is when agents hand work to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It hands out tasks.
    Employer,
    /// It does them.
    Employee,
}

impl AgentSettings {
    /// The role of the agent with this name.
    pub fn role(&self, agent: &str) -> Role {
        if AgentProgram::named(agent) == Some(self.employer) {
            Role::Employer
        } else {
            Role::Employee
        }
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            instructions: true,
            speak_while_working: true,
            thinking: Suggestions::Suggest,
            compacting: Suggestions::Suggest,
            employer: AgentProgram::ClaudeCode,
            linear: true,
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

/// Whether an agent suggests something to the user by itself, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Suggestions {
    Off,
    /// It tells the user in its message.
    Suggest,
    /// Riggy says it too.
    SuggestAloud,
}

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
    /// Those of the bubbles, the settings and the monitors.
    pub colors: Colours,
    pub mascot: MascotSettings,
    /// Where the further mascots stand and how they are turned, if the user has changed it.
    pub agent_places: BTreeMap<AgentProgram, MascotPlace>,
    /// The colours the user has chosen for them.
    pub agent_colors: BTreeMap<AgentProgram, AgentColours>,
    pub room: RoomSettings,
    pub look: Look,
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
            room: RoomSettings::default(),
            look: Look::default(),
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

    /// A tray can open the shared room or change one Riggy's visibility.
    pub fn choose_for(&mut self, agent: AgentProgram, shown: View) {
        if self.shown == View::Off && shown == View::Window {
            self.show_all(shown);
        } else {
            self.show_for(agent, shown);
        }
    }

    /// Shows or hides just this Riggy, changing the common place if needed.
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

    /// The colours in which this agent's Riggy differs from the first.
    pub fn colours_of(&self, agent: AgentProgram) -> AgentColours {
        let usual = AgentColours::usual(agent);
        let chosen = self.agent_colors.get(&agent);
        chosen.map_or_else(|| usual.clone(), |chosen| chosen.or(&usual))
    }

    /// How this agent's Riggy looks.
    pub fn look_of(&self, agent: AgentProgram) -> Look {
        self.colours_of(agent).put_on(self.look.clone())
    }

    /// Where the further mascot of this agent stands and how it is turned.
    pub fn place_of(&self, agent: AgentProgram) -> MascotPlace {
        self.agent_places.get(&agent).cloned().unwrap_or_default()
    }

    /// What the view has to be started with; none while nothing is shown.
    pub fn stage(&self) -> Option<Stage> {
        match self.shown {
            View::Off => None,
            View::Mascot => Some(Stage {
                in_room: false,
                card: self.mascot.card,
            }),
            View::Window => Some(Stage {
                in_room: true,
                card: GraphicsCard::Strongest,
            }),
        }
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
    /// Where the user has put it, one place per screen and the latest first. Empty for the bottom right corner.
    pub places: Vec<Place>,
}

impl MascotSettings {
    /// The smallest and the largest size.
    pub const SIZES: (u32, u32) = (120, 2000);
    /// The smallest and the largest letters in its bubble.
    pub const BUBBLE_TEXTS: (u32, u32) = (12, 36);
    /// How far it can be turned up and down, in degrees.
    pub const TILT_LIMIT: f32 = 90.0;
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
            size: 420,
            turn: -18.0,
            tilt: 0.0,
            flight_time: 0.8,
            card: GraphicsCard::PowerSaving,
            desktop_light: false,
            look_at_pointer: true,
            pointer_distance: 0.75,
            pointer_speed: 1.0,
            bubbles: Bubbles::Always,
            bubble_text: 17,
            places: Vec::new(),
        }
    }
}

/// What the user can change by handling one mascot on the desktop.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MascotPlace {
    pub size: u32,
    pub turn: f32,
    pub tilt: f32,
    pub places: Vec<Place>,
}

impl MascotPlace {
    pub fn of(mascot: &MascotSettings) -> Self {
        Self {
            size: mascot.size,
            turn: mascot.turn,
            tilt: mascot.tilt,
            places: mascot.places.clone(),
        }
    }

    pub fn put_on(&self, mut mascot: MascotSettings) -> MascotSettings {
        mascot.size = self.size;
        mascot.turn = self.turn;
        mascot.tilt = self.tilt;
        mascot.places.clone_from(&self.places);
        mascot
    }
}

impl Default for MascotPlace {
    fn default() -> Self {
        Self::of(&MascotSettings::default())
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

/// The window of the room as the user has left it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct RoomSettings {
    /// Its size in pixels while it is not maximised.
    pub width: u32,
    pub height: u32,
    pub maximised: bool,
}

impl RoomSettings {
    /// The shortest and the longest side.
    pub const SIDES: (u32, u32) = (240, 7680);
}

impl Default for RoomSettings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            maximised: false,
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
    /// In the room, in a window of any size. Version 0.5 had two of them with fixed formats.
    #[serde(alias = "room-wide", alias = "room-tall")]
    Window,
}

impl View {
    pub fn is_room(self) -> bool {
        self == Self::Window
    }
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

/// How words are pronounced: per language the word as it is written and as it is spoken.
pub type Words = BTreeMap<Language, BTreeMap<String, String>>;

/// How one word is pronounced from now on; none to forget it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WordChange {
    pub language: Language,
    pub written: String,
    pub spoken: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_effect_is_played_with_its_own_strength_and_noise() {
        let mut speech = VoiceSettings::default();
        assert_eq!(speech.delivery().noise, 0.0);
        speech.effect = VoiceEffect::RadioStrong;
        *speech.noise.of(VoiceEffect::Radio).unwrap() = 0.5;
        assert_eq!(speech.delivery().noise, 0.5);
        *speech.strength.of(VoiceEffect::Hologram).unwrap() = 0.6;
        assert_eq!(speech.delivery().strength, 1.0);
        speech.effect = VoiceEffect::Hologram;
        assert_eq!(speech.delivery().strength, 0.6);
        assert_eq!(speech.delivery().noise, 0.0);
    }

    #[test]
    fn changes_hold_only_what_was_touched() {
        let before = Settings::default();
        let mut now = before.clone();
        now.speech.voice.tempo = 2.0;
        now.view.shown = View::Off;
        let changes = now.changes_since(&before);
        assert_eq!(changes.len(), 2);
        // Somebody else has changed another part meanwhile.
        let mut present = before.clone();
        present.view.click_through = !before.view.click_through;
        for change in changes {
            change.apply(&mut present);
        }
        assert_eq!(present.speech.voice.tempo, 2.0);
        assert_eq!(present.view.shown, View::Off);
        assert_ne!(present.view.click_through, before.view.click_through);
        assert_eq!(now.changes_since(&now), []);
    }

    #[test]
    fn every_part_of_the_settings_can_be_changed() {
        let before = Settings::default();
        let changed: [fn(&mut Settings); 15] = [
            |s| s.set_up = !s.set_up,
            |s| s.speech.on = !s.speech.on,
            |s| {
                s.agent_voices
                    .insert(AgentProgram::ALL[0], VoiceSettings::default());
            },
            |s| s.servers.searching = !s.servers.searching,
            |s| s.agents.instructions = !s.agents.instructions,
            |s| s.search.updates = !s.search.updates,
            |s| s.reading.pause += 1,
            |s| s.browser.use_browser_mcp = !s.browser.use_browser_mcp,
            |s| s.vpn.files.push("vpn.conf".into()),
            |s| {
                s.vpn
                    .signed_in
                    .insert("example.org".into(), "vpn.conf".into());
            },
            |s| s.view.click_through = !s.view.click_through,
            |s| s.view.shown = View::Off,
            |s| s.view.mascot.size += 1,
            |s| s.view.room.width += 1,
            |s| s.start.at_login = !s.start.at_login,
        ];
        for change in changed {
            let mut now = before.clone();
            change(&mut now);
            let mut present = before.clone();
            for change in now.changes_since(&before) {
                change.apply(&mut present);
            }
            assert_ne!(now, before);
            assert_eq!(present, now);
        }
    }

    #[test]
    fn tray_visibility_belongs_to_one_riggy_and_the_settings_page_shows_them_all() {
        let first = AgentProgram::ClaudeCode;
        let codex = AgentProgram::Codex;
        let mut settings = Settings::default();
        Change::Shown(View::Off).apply(&mut settings);
        settings.view.choose_for(codex, View::Mascot);
        assert_eq!(settings.view.shown_for(first), View::Off);
        assert_eq!(settings.view.shown_for(codex), View::Mascot);
        settings.view.choose_for(first, View::Mascot);
        settings.view.choose_for(codex, View::Off);
        assert_eq!(settings.view.shown_for(first), View::Mascot);
        settings.view.choose_for(first, View::Window);
        assert_eq!(settings.view.shown_for(first), View::Window);
        assert_eq!(settings.view.shown_for(codex), View::Off);
        Change::Shown(View::Mascot).apply(&mut settings);
        assert!(
            AgentProgram::ALL
                .into_iter()
                .all(|agent| settings.view.shown_for(agent) == View::Mascot)
        );
    }

    #[test]
    fn click_through_has_a_tray_override_and_the_settings_switch_sets_every_mascot() {
        let first = AgentProgram::ClaudeCode;
        let codex = AgentProgram::Codex;
        let mut settings = Settings::default();
        settings.view.toggle_click_through_for(first);
        assert!(!settings.view.click_through_for(first));
        assert!(settings.view.click_through_for(codex));
        Change::ClickThrough(false).apply(&mut settings);
        assert!(!settings.view.click_through_for(first));
        assert!(!settings.view.click_through_for(codex));
        assert!(settings.view.agent_click_through.is_empty());
    }

    #[test]
    fn colours_follow_the_desktop_unless_the_user_has_chosen() {
        let (dark, light) = (Some(Scheme::Dark), Some(Scheme::Light));
        assert_eq!(Colours::System.scheme(light), Scheme::Light);
        assert_eq!(Colours::System.scheme(dark), Scheme::Dark);
        assert_eq!(Colours::System.scheme(None), Scheme::Dark);
        assert_eq!(Colours::Light.scheme(dark), Scheme::Light);
        assert_eq!(Colours::Dark.scheme(light), Scheme::Dark);
    }

    #[test]
    fn bubbles_stand_in_for_a_missing_voice() {
        let mut speech = SpeechSettings::default();
        let shown = |speech: &SpeechSettings, server| {
            Bubbles::WithoutVoice.are_shown(speech.have_voice(&server))
        };
        assert!(!shown(&speech, ServerState::Ready));
        assert!(!shown(&speech, ServerState::Starting));
        assert!(shown(&speech, ServerState::Failed("no model".into())));
        speech.on = false;
        assert!(shown(&speech, ServerState::Off));
    }
}
