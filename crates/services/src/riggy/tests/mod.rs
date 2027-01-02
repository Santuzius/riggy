mod coming;
mod messages;
mod offers;
mod speaking;
mod windows;

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use riggy_domain::agent::{PageReason, Visit};
use riggy_domain::agent_browser::{self, BrowserChange, InstalledBrowser};
use riggy_domain::language::Language;
use riggy_domain::messages::McpServer;
use riggy_domain::search::PageState;
use riggy_domain::settings::{Bubbles, View, VoiceModel, VoiceSettings, WordChange, Words};
use riggy_domain::skills::SkillUse;
use riggy_domain::speech::{Delivery, ServerState, Spoken, VoiceEffect, VoiceFiles};

use super::speaking::VIEW_START;
use super::*;
use crate::fakes::{
    FakeAgentFiles, FakeAgents, FakeBrowser, FakeClock, FakeDownload, FakeMessageFile, FakeOthers,
    FakePackDownload, FakeSearchPage, FakeServer, FakeSound, FakeStore, FakeSwitch, FakeVpns,
};

struct Scene {
    riggy: Arc<Riggy>,
    store: Arc<FakeStore>,
    server: Arc<FakeServer>,
    deliveries: Arc<Mutex<Vec<Delivery>>>,
    view: FakeSwitch,
    autostart: FakeSwitch,
    browser: FakeBrowser,
    others: FakeOthers,
    files: FakeAgentFiles,
    messages: FakeMessageFile,
    search: Arc<FakePackDownload>,
    plugins: Arc<FakePackDownload>,
    reader: Arc<FakePackDownload>,
}

fn scene(endless: bool) -> Scene {
    let store = Arc::new(FakeStore {
        words: [
            Mutex::new(
                [(
                    Language::English,
                    [("GIF".to_string(), "jiff".to_string())].into(),
                )]
                .into(),
            ),
            Mutex::default(),
        ],
        ..Default::default()
    });
    store.settings.lock().unwrap().speech.pause = 0.0;
    store.settings.lock().unwrap().set_up = true;
    started(store, endless, false)
}

fn started(store: Arc<FakeStore>, endless: bool, asleep: bool) -> Scene {
    let server = Arc::new(FakeServer::default());
    let deliveries = Arc::new(Mutex::new(Vec::new()));
    let (view, autostart) = (FakeSwitch::default(), FakeSwitch::default());
    let browser = FakeBrowser::default();
    let others = FakeOthers::default();
    let files = FakeAgentFiles::default();
    let messages = FakeMessageFile::default();
    let search = Arc::new(FakePackDownload::default());
    let plugins = Arc::new(FakePackDownload::default());
    let reader = Arc::new(FakePackDownload::default());
    let riggy = Riggy::started(
        Ports {
            store: store.clone(),
            server: server.clone(),
            sound: Box::new(FakeSound {
                endless,
                deliveries: deliveries.clone(),
            }),
            others: Box::new(others.clone()),
            view: Box::new(view.clone()),
            autostart: Box::new(autostart.clone()),
            download: Box::new(FakeDownload::default()),
            search: search.clone(),
            plugins: plugins.clone(),
            reader: reader.clone(),
            search_page: Box::new(FakeSearchPage),
            vpns: Arc::new(FakeVpns),
            browser: Box::new(browser.clone()),
            agents: Box::new(FakeAgents::default()),
            agent_files: Box::new(files.clone()),
            messages: Box::new(messages.clone()),
            clock: Box::new(FakeClock::default()),
            servers: Servers::default(),
        },
        asleep,
    );
    Scene {
        riggy,
        store,
        server,
        deliveries,
        view,
        autostart,
        browser,
        others,
        files,
        messages,
        search,
        plugins,
        reader,
    }
}

fn codex() -> Caller {
    Caller {
        id: AgentId(1),
        name: "Codex".into(),
        ancestors: vec![100],
    }
}

fn message(text: &str) -> Message {
    Message {
        text: text.into(),
        language: Language::English,
        state: AgentState::Working,
        user: None,
    }
}

/// The next event about speech.
fn speaking(events: &Receiver<Event>) -> Option<Spoken> {
    loop {
        if let Event::Speaking { spoken, .. } = events.recv_timeout(Duration::from_secs(5)).unwrap()
        {
            return spoken;
        }
    }
}

fn caller(program: AgentProgram, id: u64) -> Caller {
    Caller {
        id: AgentId(id),
        name: program.name().into(),
        ancestors: vec![],
    }
}

fn figures(riggy: &Riggy) -> Vec<AgentProgram> {
    riggy
        .settings_joined()
        .try_iter()
        .find_map(|event| match event {
            Event::Figures(figures) => Some(figures),
            _ => None,
        })
        .unwrap()
}

fn put_to_sleep(riggy: &Riggy) {
    riggy.update(false, false, |_, sleep, sessions| {
        sleep.sleep_all();
        sessions.put_away_calls();
    });
}
