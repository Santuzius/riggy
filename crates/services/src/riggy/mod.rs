//! The core: takes what the agents say, speaks it and tells the views what to show.

mod coming;
mod entries;
mod messages;
mod offers;
mod settings;
mod speaking;
#[cfg(test)]
mod tests;
mod windows;

use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use riggy_domain::agent::{AgentId, AgentSession, AgentState, Caller, Message, Page, Said};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::greeting::Scene;
use riggy_domain::history::Told;
use riggy_domain::messages::{Answer, Event, Offer, Servers};
use riggy_domain::ports::{
    AgentBrowser, AgentEvents, AgentFiles, AgentPrograms, Autostart, Clock, MessageFile,
    OtherSounds, PackDownload, SearchPage, SettingsStore, SoundOutput, SpeechServer, ViewProgram,
    VoiceDownload, Vpns,
};
use riggy_domain::settings::{GraphicsCard, Settings};

use crate::audience::Audience;
use crate::history::History;
use crate::presence::Presence;
use crate::sessions::Sessions;
use crate::sleep::Sleep;
use crate::speech::SpeechQueue;

pub use speaking::Silence;

/// What Riggy works with, chosen where it starts.
pub struct Ports {
    pub store: Arc<dyn SettingsStore>,
    pub server: Arc<dyn SpeechServer>,
    pub sound: Box<dyn SoundOutput>,
    pub others: Box<dyn OtherSounds>,
    pub view: Box<dyn ViewProgram>,
    pub autostart: Box<dyn Autostart>,
    pub download: Box<dyn VoiceDownload>,
    pub search: Arc<dyn PackDownload>,
    pub plugins: Arc<dyn PackDownload>,
    /// The browser that reads pages.
    pub reader: Arc<dyn PackDownload>,
    pub search_page: Box<dyn SearchPage>,
    pub vpns: Arc<dyn Vpns>,
    pub browser: Box<dyn AgentBrowser>,
    pub agents: Box<dyn AgentPrograms>,
    pub agent_files: Box<dyn AgentFiles>,
    pub messages: Box<dyn MessageFile>,
    pub clock: Box<dyn Clock>,
    pub servers: Servers,
}

pub struct Riggy {
    store: Arc<dyn SettingsStore>,
    server: Arc<dyn SpeechServer>,
    view: Box<dyn ViewProgram>,
    autostart: Box<dyn Autostart>,
    download: Box<dyn VoiceDownload>,
    search: Arc<dyn PackDownload>,
    plugins: Arc<dyn PackDownload>,
    reader: Arc<dyn PackDownload>,
    search_page: Box<dyn SearchPage>,
    vpns: Arc<dyn Vpns>,
    browser: Box<dyn AgentBrowser>,
    agents: Box<dyn AgentPrograms>,
    agent_files: Box<dyn AgentFiles>,
    /// The files in which Riggy keeps a section with rules now.
    rules: Mutex<HashMap<AgentProgram, String>>,
    settings: Arc<Mutex<Settings>>,
    /// The settings as they were read or kept last, to notice when the user edits the file.
    stored: Mutex<Settings>,
    /// Locked after the settings.
    sleep: Mutex<Sleep>,
    /// What the audience knows about it.
    offer: Mutex<Offer>,
    /// The number of views that are connected.
    views: AtomicUsize,
    /// When a view was started, or asked for again.
    view_asked: Mutex<Option<Instant>>,
    /// The graphics card of the view that came last.
    last_card: Mutex<Option<GraphicsCard>>,
    sessions: Mutex<Sessions>,
    /// Locked after the sessions, and while the audience hears of a change, so that a new window misses nothing.
    history: Mutex<History>,
    /// Where the Riggies stand that greet the user now.
    scene: Mutex<Scene>,
    audience: Arc<Audience>,
    speech: SpeechQueue,
}

impl Riggy {
    /// Riggy with the kept settings, asleep if it was not the user who started it. Where nothing is kept yet, it opens the settings and is awake.
    pub fn started(ports: Ports, asleep: bool) -> Arc<Self> {
        let settings = ports.store.settings().unwrap_or_else(|err| {
            eprintln!("riggy: {err}; starting with the defaults");
            Settings {
                set_up: true,
                ..Settings::default()
            }
        });
        let set_up = settings.set_up;
        let mut sleep = Sleep::default();
        // Without either switch only a click could wake it.
        let can_be_woken = settings.start.with_greeting || settings.start.with_agent;
        if asleep && set_up && can_be_woken {
            sleep.sleep_all();
        }
        let mut sessions = Sessions::default();
        if !sleep.all_asleep(&[]) {
            // The user has started it and wants to see that.
            sessions.stand_in(&settings.agents);
        }
        let presence = Presence::of(&settings, &sleep, &sessions);
        ports.server.adapt(&presence.in_effect(&settings).speech);
        if let Err(err) = ports.autostart.set(settings.start.at_login) {
            eprintln!("riggy: {err}");
        }
        ports.browser.keep_vpn(&settings.vpn);
        let offer = Mutex::new(Offer {
            server: ports.server.state(),
            voices: ports.server.voices(),
            voice_files: ports.download.files(&settings.speech),
            search: ports.search.state(),
            plugins: ports.plugins.state(),
            reader: ports.reader.state(),
            search_page: ports.search_page.keep(settings.search.page()),
            // Looked up with the first round.
            vpn_faults: Vec::new(),
            can_dim: ports.others.is_offered(),
            servers: ports.servers,
            wakes_codex: None,
            browser: None,
            agents: ports.agents.installed(),
            skills: Vec::new(),
            rules_trouble: Vec::new(),
        });
        let history = History::read(settings.messages.keep, ports.messages, ports.clock);
        let stored = Mutex::new(settings.clone());
        let settings = Arc::new(Mutex::new(settings));
        let audience = Arc::new(Audience::default());
        let speech = SpeechQueue::started(
            ports.server.clone(),
            ports.sound,
            ports.others,
            audience.clone(),
            settings.clone(),
        );
        let riggy = Arc::new(Self {
            store: ports.store,
            server: ports.server,
            view: ports.view,
            autostart: ports.autostart,
            download: ports.download,
            search: ports.search,
            plugins: ports.plugins,
            reader: ports.reader,
            search_page: ports.search_page,
            vpns: ports.vpns,
            browser: ports.browser,
            agents: ports.agents,
            agent_files: ports.agent_files,
            rules: Mutex::default(),
            settings,
            stored,
            sleep: Mutex::new(sleep),
            offer,
            views: AtomicUsize::new(0),
            view_asked: Mutex::default(),
            last_card: Mutex::default(),
            sessions: Mutex::new(sessions),
            history: Mutex::new(history),
            scene: Mutex::default(),
            audience,
            speech,
        });
        riggy.run_view(presence.card);
        if !set_up {
            riggy.open_settings();
        }
        riggy
    }

    /// The agent Riggy works for now, or worked for last.
    pub fn present(&self) -> Option<AgentSession> {
        let present = self.sessions.lock().unwrap().present();
        present.map(|present| present.session)
    }

    /// The latest state of each connected program, in the order they are shown.
    pub fn connected_sessions(&self) -> Vec<AgentSession> {
        self.sessions
            .lock()
            .unwrap()
            .connected_sessions()
            .cloned()
            .collect()
    }

    /// Something the user wanted did not work.
    pub fn complain(&self, reason: String) {
        eprintln!("riggy: {reason}");
        self.audience.tell(&Event::Trouble(reason));
    }

    /// Changes presence and publishes the resulting view state while holding the same locks.
    fn update(
        &self,
        keep_settings: bool,
        retry_view: bool,
        change: impl FnOnce(&mut Settings, &mut Sleep, &mut Sessions),
    ) {
        let mut settings = self.settings.lock().unwrap();
        let mut sleep = self.sleep.lock().unwrap();
        let mut sessions = self.sessions.lock().unwrap();
        let before = settings.clone();
        let old = Presence::of(&before, &sleep, &sessions);
        let old_programs = sessions.programs();
        change(&mut settings, &mut sleep, &mut sessions);
        if let Some((left, come)) = sessions.relieve(&settings.agents)
            && !sleep.is_asleep(left)
        {
            sleep.wake(come);
        }

        if *settings != before {
            if keep_settings && *settings != before {
                self.keep(&settings);
            }
            self.settings_changed(&before, &settings);
        }
        let now = Presence::of(&settings, &sleep, &sessions);
        let speech_was_on = before.speech.on && !old.asleep;
        let effective = now.in_effect(&settings);
        if speech_was_on != effective.speech.on || before.speech != settings.speech {
            if !effective.speech.on {
                self.speech.clear();
            }
            self.server.adapt(&effective.speech);
        }
        if self.is_in_sight(now.card) {
            sessions.see(|session| now.shows(session));
        }
        let programs = sessions.programs();
        if programs != old_programs {
            self.audience.tell(&Event::Shown(programs));
        }
        if now.figures != old.figures {
            self.audience.tell(&Event::Figures(now.figures));
        }
        if now.sleeping != old.sleeping || now.asleep != old.asleep {
            self.audience.tell(&Event::Asleep {
                all: now.asleep,
                programs: now.sleeping,
            });
        }
        if now.card != old.card || (retry_view && now.card.is_some() && !self.is_in_sight(now.card))
        {
            self.run_view(now.card);
        }
    }

    fn change_sessions(&self, change: impl FnOnce(&mut Sessions)) {
        self.update(false, false, |_, _, sessions| change(sessions));
    }
}

impl AgentEvents for Riggy {
    fn spoke(&self, agent: &Caller, message: Message) -> Answer {
        self.update(true, false, |settings, sleep, sessions| {
            let program = AgentProgram::for_name(&agent.name);
            if AgentProgram::named(&agent.name).is_some() {
                settings.agents.use_agent(program, true);
            }
            let is_new = !sessions.is_at_work(agent.id);
            sleep.hear(
                program,
                &settings.start,
                message.state,
                message.user,
                is_new,
            );
            sessions.spoke(agent, &message);
        });
        self.remember(agent, message.text.clone(), message.language, message.state);
        let session = AgentSession {
            id: agent.id,
            name: agent.name.clone(),
            state: message.state,
            text: message.text,
        };
        self.deliver(&session, message.language)
    }

    fn shows(&self, agent: &Caller, page: Page) -> Result<Answer, String> {
        self.browser
            .show(&self.settings().browser, Some(&page.url))?;
        let state = if page.reason.needs_user() {
            AgentState::Question
        } else {
            AgentState::Working
        };
        let mut id = agent.id;
        self.update(false, false, |settings, sleep, sessions| {
            let program = AgentProgram::for_name(&agent.name);
            sleep.hear(
                program,
                &settings.start,
                state,
                None,
                !sessions.is_at_work(id),
            );
            id = sessions.showed(agent, &page);
        });
        self.remember(agent, page.text.clone(), page.language, state);
        let session = AgentSession {
            id,
            name: agent.name.clone(),
            state,
            text: page.text,
        };
        Ok(self.deliver(&session, page.language))
    }

    fn last_said(&self, agent: &Caller) -> Option<Said> {
        self.sessions.lock().unwrap().last_said(agent)
    }

    fn helps(&self, agent: &Caller, state: AgentState, text: String) {
        self.update(false, false, |settings, sleep, sessions| {
            let program = AgentProgram::for_name(&agent.name);
            sleep.hear(
                program,
                &settings.start,
                state,
                None,
                !sessions.is_at_work(agent.id),
            );
            sessions.helped(agent, state, &text);
        });
    }

    fn gave(&self, agent: &Caller, employee: &str, task: &str) {
        let what = Told::Gave {
            employee: employee.into(),
            task: task.into(),
        };
        self.add_to_history(agent, what);
    }

    fn left(&self, agent: AgentId) {
        self.change_sessions(|sessions| sessions.left(agent));
    }
}
