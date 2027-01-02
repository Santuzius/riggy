//! Stand-ins for the adapters, for the tests of the services.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};

use riggy_domain::agent_browser::{BrowserChange, BrowserChoices};
use riggy_domain::agent_programs::{AgentProgram, Entered};
use riggy_domain::history::Entry;
use riggy_domain::messages::McpServer;
use riggy_domain::packs::{PackState, Present, Update};
use riggy_domain::ports::{
    AgentBrowser, AgentFiles, AgentPrograms, Autostart, Clock, MessageFile, OtherSounds,
    PackDownload, Playback, SearchPage, SettingsStore, SoundOutput, SpeechServer, ViewProgram,
    VoiceDownload, Vpns,
};
use riggy_domain::search::PageState;
use riggy_domain::settings::{
    BrowserSettings, Dimming, GraphicsCard, Settings, SpeechSettings, VoiceModel, WordChange, Words,
};
use riggy_domain::skills::Skill;
use riggy_domain::speech::{Delivery, Loudness, ServerState, Utterance, VoiceFiles};

/// Keeps the settings in memory.
#[derive(Default)]
pub struct FakeStore {
    pub settings: Mutex<Settings>,
    /// For the large model and for the small one.
    pub words: [Mutex<Words>; 2],
    pub default_words: [Mutex<Words>; 2],
    /// What is in the file of the last export.
    pub exported: Mutex<Option<Settings>>,
}

impl SettingsStore for FakeStore {
    fn settings(&self) -> Result<Settings, String> {
        Ok(self.settings.lock().unwrap().clone())
    }

    fn keep(&self, settings: &Settings) -> Result<(), String> {
        *self.settings.lock().unwrap() = settings.clone();
        Ok(())
    }

    fn words(&self, model: VoiceModel) -> Words {
        self.words[model as usize].lock().unwrap().clone()
    }

    fn default_words(&self, model: VoiceModel) -> Words {
        self.default_words[model as usize].lock().unwrap().clone()
    }

    fn change_word(&self, model: VoiceModel, change: &WordChange) -> Result<(), String> {
        let mut words = self.words[model as usize].lock().unwrap();
        let words = words.entry(change.language).or_default();
        match &change.spoken {
            Some(spoken) => words.insert(change.written.clone(), spoken.clone()),
            None => words.remove(&change.written),
        };
        Ok(())
    }

    fn export(&self, settings: &Settings, _: &str) -> Result<(), String> {
        *self.exported.lock().unwrap() = Some(settings.clone());
        Ok(())
    }

    fn import(&self, _: &str) -> Result<Settings, String> {
        let exported = self.exported.lock().unwrap();
        exported.clone().ok_or_else(|| "there is no file".into())
    }
}

/// Is ready while speech is on, and keeps what it was asked to say.
pub struct FakeServer {
    pub state: Mutex<ServerState>,
    pub said: Mutex<Vec<Utterance>>,
}

impl Default for FakeServer {
    fn default() -> Self {
        Self {
            state: Mutex::new(ServerState::Off),
            said: Mutex::default(),
        }
    }
}

impl SpeechServer for FakeServer {
    fn adapt(&self, settings: &SpeechSettings) {
        *self.state.lock().unwrap() = if settings.on {
            ServerState::Ready
        } else {
            ServerState::Off
        };
    }

    fn state(&self) -> ServerState {
        self.state.lock().unwrap().clone()
    }

    fn voices(&self) -> Vec<String> {
        vec!["serena".into()]
    }

    fn speech(
        &self,
        utterance: &Utterance,
        samples: &mut dyn FnMut(&[f32]) -> bool,
    ) -> Result<(), String> {
        self.said.lock().unwrap().push(utterance.clone());
        samples(&[0.5; 10]);
        Ok(())
    }
}

/// Plays everything at once, or never ends while `endless` is set.
#[derive(Default)]
pub struct FakeSound {
    pub endless: bool,
    pub deliveries: Arc<Mutex<Vec<Delivery>>>,
}

impl SoundOutput for FakeSound {
    fn playback(
        &self,
        delivery: Delivery,
        heard: Sender<Loudness>,
    ) -> Result<Box<dyn Playback>, String> {
        self.deliveries.lock().unwrap().push(delivery);
        Ok(Box::new(FakePlayback {
            heard,
            endless: self.endless,
        }))
    }
}

struct FakePlayback {
    heard: Sender<Loudness>,
    endless: bool,
}

impl Playback for FakePlayback {
    fn push(&mut self, samples: &[f32]) {
        let _ = self.heard.send(Loudness {
            at: 0,
            level: samples[0],
            bands: [0.0; riggy_domain::speech::BANDS],
        });
    }

    fn finish(&mut self) {}

    fn played(&self) -> bool {
        !self.endless
    }
}

/// Keeps what was wished.
#[derive(Clone, Default)]
pub struct FakeOthers(pub Arc<Mutex<Vec<Option<Dimming>>>>);

impl OtherSounds for FakeOthers {
    fn is_offered(&self) -> bool {
        true
    }

    fn dim(&self, dimming: Option<Dimming>) {
        self.0.lock().unwrap().push(dimming);
    }
}

/// Stands in for everything that is only switched on and off, and keeps the order.
#[derive(Clone, Default)]
pub struct FakeSwitch(
    pub Arc<Mutex<Vec<bool>>>,
    /// How often the settings were opened.
    pub Arc<AtomicUsize>,
);

impl FakeSwitch {
    pub fn last(&self) -> Option<bool> {
        self.0.lock().unwrap().last().copied()
    }
}

impl ViewProgram for FakeSwitch {
    fn run(&self, card: Option<GraphicsCard>) {
        self.0.lock().unwrap().push(card.is_some());
    }

    fn open_settings(&self) {
        self.1.fetch_add(1, Ordering::Relaxed);
    }
}

impl Autostart for FakeSwitch {
    fn set(&self, on: bool) -> Result<(), String> {
        self.0.lock().unwrap().push(on);
        Ok(())
    }
}

/// Is halfway through as soon as it is started.
#[derive(Default)]
pub struct FakeDownload(AtomicBool);

impl VoiceDownload for FakeDownload {
    fn files(&self, _: &SpeechSettings) -> VoiceFiles {
        if self.0.load(Ordering::Relaxed) {
            VoiceFiles::Coming { here: 1, whole: 2 }
        } else {
            VoiceFiles::Missing(2)
        }
    }

    fn start(&self, _: &SpeechSettings) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn stop(&self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// Has a first version as soon as it is started, and counts how often it was to look for a new one.
#[derive(Default)]
pub struct FakePackDownload(AtomicBool, pub AtomicUsize);

impl PackDownload for FakePackDownload {
    fn state(&self) -> PackState {
        let is_here = self.0.load(Ordering::Relaxed);
        let version = || Present::Fetched("2027.01.01".into());
        PackState {
            present: is_here.then(version).unwrap_or_default(),
            update: Update::None,
        }
    }

    fn start(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    fn stop(&self) {}

    fn keep_new(&self) {
        self.1.fetch_add(1, Ordering::Relaxed);
    }
}

pub struct FakeVpns;

impl Vpns for FakeVpns {
    fn keep(&self, files: &[&str]) -> Vec<Option<String>> {
        let fault = |file: &&str| file.contains("missing").then(|| "it is missing".into());
        files.iter().map(fault).collect()
    }
}

/// A page that gets every port but the low ones.
pub struct FakeSearchPage;

impl SearchPage for FakeSearchPage {
    fn keep(&self, port: Option<u16>) -> PageState {
        match port {
            None => PageState::Closed,
            Some(0..1024) => PageState::Blocked("not allowed".into()),
            Some(_) => PageState::Open,
        }
    }
}

/// Keeps the addresses it was asked to show, and refuses those with "broken" in them. Of the choices only the browser can be changed.
#[derive(Clone, Default)]
pub struct FakeBrowser(pub Arc<Mutex<Vec<String>>>, pub Arc<Mutex<BrowserChoices>>);

impl AgentBrowser for FakeBrowser {
    fn while_marked(&self, _: &BrowserSettings, _: &mut dyn FnMut(&str)) -> Result<(), String> {
        unreachable!("only the agents' servers do this")
    }

    fn choices(&self, _: &BrowserSettings) -> Result<BrowserChoices, String> {
        Ok(self.1.lock().unwrap().clone())
    }

    fn change(&self, _: &BrowserSettings, change: &BrowserChange) -> Result<(), String> {
        let BrowserChange::Use(key) = change else {
            return Err("it only knows one thing".into());
        };
        self.1.lock().unwrap().browser = Some(key.clone());
        Ok(())
    }

    fn show(&self, _: &BrowserSettings, url: Option<&str>) -> Result<(), String> {
        let url = url.unwrap_or("nothing new");
        if url.contains("broken") {
            return Err("the browser is broken".into());
        }
        self.0.lock().unwrap().push(url.into());
        Ok(())
    }
}

/// Claude Code has an entry for the browser already, and Codex takes none. Keeps whether Codex is held.
#[derive(Default)]
pub struct FakeAgents(AtomicBool);

impl AgentPrograms for FakeAgents {
    fn installed(&self) -> Vec<AgentProgram> {
        AgentProgram::ALL.into()
    }

    fn enter(
        &self,
        agent: AgentProgram,
        server: McpServer,
        _: &[String],
    ) -> Result<Entered, String> {
        match (agent, server) {
            (AgentProgram::Codex, _) => Err("no".into()),
            (_, McpServer::Speaking) => Ok(Entered::Added),
            (_, _) => Ok(Entered::WasThere),
        }
    }

    fn is_codex_held(&self, _: &str) -> Option<bool> {
        Some(self.0.load(Ordering::Relaxed))
    }

    fn hold_codex(&self, command: &str, is_on: bool) -> Result<(), String> {
        assert_eq!(command, "riggy hold-codex");
        self.0.store(is_on, Ordering::Relaxed);
        Ok(())
    }
}

/// Keeps the sections by their files, and refuses files with "broken" in their names. There is one skill.
#[derive(Clone, Default)]
pub struct FakeAgentFiles(pub Arc<Mutex<BTreeMap<String, String>>>);

impl AgentFiles for FakeAgentFiles {
    fn skills(&self, _: &str) -> Vec<Skill> {
        vec![Skill::read("Be brief.", "talk", "SKILL.md".into(), None)]
    }

    fn keep_section(&self, file: &str, section: Option<&str>) -> Result<(), String> {
        if file.contains("broken") {
            return Err("the file is broken".into());
        }
        let mut files = self.0.lock().unwrap();
        match section {
            Some(section) => files.insert(file.into(), section.into()),
            None => files.remove(file),
        };
        Ok(())
    }
}

/// Keeps the messages in memory; none while there is no file.
#[derive(Clone, Default)]
pub struct FakeMessageFile(Arc<Mutex<Option<Vec<Entry>>>>);

impl FakeMessageFile {
    pub fn saved(&self) -> Option<Vec<Entry>> {
        self.0.lock().unwrap().clone()
    }
}

impl MessageFile for FakeMessageFile {
    fn entries(&self) -> Result<Vec<Entry>, String> {
        Ok(self.saved().unwrap_or_default())
    }

    fn add(&self, entry: &Entry) -> Result<(), String> {
        let mut saved = self.0.lock().unwrap();
        saved.get_or_insert_default().push(entry.clone());
        Ok(())
    }

    fn replace(&self, entries: &[Entry]) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(entries.into());
        Ok(())
    }

    fn remove(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
}

/// Stands still at noon until a test moves it.
#[derive(Clone)]
pub struct FakeClock(pub Arc<AtomicU64>);

impl Default for FakeClock {
    fn default() -> Self {
        Self(Arc::new((100 * 24 * 60 * 60 + 12 * 60 * 60).into()))
    }
}

impl Clock for FakeClock {
    fn now(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }

    fn midnight(&self) -> u64 {
        self.now() / (24 * 60 * 60) * (24 * 60 * 60)
    }
}
