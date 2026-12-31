//! The core: takes what the agents say, speaks it and tells the views what to show.

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentId, AgentSession, AgentState, Caller, Message, Page, Said, Visit};
use riggy_domain::agent_browser::{self, BrowserChange};
use riggy_domain::agent_programs::{AgentProgram, Entered};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Event, McpServer, Offer, Servers};
use riggy_domain::ports::{
    AgentBrowser, AgentEvents, AgentFiles, AgentPrograms, Autostart, OtherSounds, SettingsStore,
    SoundOutput, SpeechServer, ViewProgram, VoiceDownload,
};
use riggy_domain::rules;
use riggy_domain::settings::{Settings, Stage, View, VoiceModel, WordChange};
use riggy_domain::skills::Skill;
use riggy_domain::speech::{ServerState, Spoken, Utterance};

use crate::audience::Audience;
use crate::pronunciation::{spoken_text, with_defaults};
use crate::sessions::{Last, Sessions};
use crate::sleep::Sleep;
use crate::speech::{Speech, SpeechQueue};

/// How long a view may take to start. Until then it still shows what came before.
const VIEW_START: Duration = Duration::from_secs(20);

/// How long Riggy stays after a farewell, so that the user can read the agent's last words.
const FAREWELL: Duration = Duration::from_secs(10);

/// What Riggy works with, chosen where it starts.
pub struct Ports {
    pub store: Arc<dyn SettingsStore>,
    pub server: Arc<dyn SpeechServer>,
    pub sound: Box<dyn SoundOutput>,
    pub others: Box<dyn OtherSounds>,
    pub view: Box<dyn ViewProgram>,
    pub autostart: Box<dyn Autostart>,
    pub download: Box<dyn VoiceDownload>,
    pub browser: Box<dyn AgentBrowser>,
    pub agents: Box<dyn AgentPrograms>,
    pub agent_files: Box<dyn AgentFiles>,
    pub servers: Servers,
}

pub struct Riggy {
    store: Arc<dyn SettingsStore>,
    server: Arc<dyn SpeechServer>,
    view: Box<dyn ViewProgram>,
    autostart: Box<dyn Autostart>,
    download: Box<dyn VoiceDownload>,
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
    /// The place of the view that came last.
    last_stage: Mutex<Option<Stage>>,
    /// What a click on the tray icon brings back.
    last_view: Mutex<View>,
    /// When the settings were asked for in a room that may still be starting.
    settings_asked: Mutex<Option<Instant>>,
    sessions: Mutex<Sessions>,
    audience: Arc<Audience>,
    speech: SpeechQueue,
}

impl Riggy {
    /// Riggy with the kept settings, asleep if it was not the user who started it. Where nothing is kept yet, it opens the setup and is awake.
    pub fn started(ports: Ports, asleep: bool) -> Arc<Self> {
        let settings = ports.store.settings().unwrap_or_else(|err| {
            eprintln!("riggy: {err}; starting with the defaults");
            Settings {
                set_up: true,
                ..Settings::default()
            }
        });
        let settings = possible(settings, ports.view.as_ref());
        let set_up = settings.set_up;
        let sleep = if asleep && set_up {
            Sleep::from_the_start(&settings.start)
        } else {
            Sleep::default()
        };
        ports.server.adapt(&sleep.in_effect(&settings).speech);
        if let Err(err) = ports.autostart.set(settings.start.at_login) {
            eprintln!("riggy: {err}");
        }
        let offer = Mutex::new(Offer {
            server: ports.server.state(),
            voices: ports.server.voices(),
            voice_files: ports.download.files(&settings.speech),
            has_room: ports.view.has_room(),
            can_dim: ports.others.is_offered(),
            servers: ports.servers,
            browser: None,
            agents: ports.agents.installed(),
            skills: Vec::new(),
            rules_trouble: Vec::new(),
        });
        let stored = Mutex::new(settings.clone());
        let last_view = Mutex::new(shown_or_mascot(settings.view.shown));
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
            last_stage: Mutex::default(),
            last_view,
            settings_asked: Mutex::default(),
            sessions: Mutex::default(),
            audience,
            speech,
        });
        riggy.run_view(riggy.in_effect().view.stage());
        if !set_up {
            riggy.open_settings();
        }
        riggy
    }

    /// The events for a new view, first those that describe the present state. A view that the user starts by hand is shown, even if none was wanted.
    pub fn view_joined(&self) -> Receiver<Event> {
        self.views.fetch_add(1, Ordering::Relaxed);
        self.change_settings(|settings| {
            settings.view.shown = shown_or_mascot(settings.view.shown);
        });
        self.change_sleep(|sleep, _| sleep.wake());
        *self.last_stage.lock().unwrap() = self.settings().view.stage();
        self.change_sessions(Sessions::appear);
        let asked = self.settings_asked.lock().unwrap().take();
        let is_late = asked.is_some_and(|since| since.elapsed() < VIEW_START);
        self.joined(is_late.then_some(Event::OpenSettings))
    }

    /// The events for a window with the settings alone, which counts as no view.
    pub fn settings_joined(&self) -> Receiver<Event> {
        self.joined(None)
    }

    /// The present state, then what else there is to tell.
    fn joined(&self, more: Option<Event>) -> Receiver<Event> {
        let settings = self.settings.lock().unwrap();
        let sessions = self.sessions.lock().unwrap();
        let programs = sessions.programs();
        let contents = sessions.contents(&programs);
        let mut present = vec![
            Event::Settings(Box::new(settings.clone())),
            Event::Asleep(self.sleep.lock().unwrap().is_deep()),
            Event::Words(self.store.words(settings.speech.model)),
            Event::Offer(Box::new(self.offer.lock().unwrap().clone())),
            Event::Shown(programs),
            Event::Monitors(contents),
        ];
        present.extend(more);
        self.audience.joined(present)
    }

    /// A view has gone. The settings stay: it may have crashed, or the user logs out.
    pub fn view_left(&self) {
        self.views.fetch_sub(1, Ordering::Relaxed);
    }

    /// A view is open and stays so. One that is switched off may still need a moment to close.
    pub fn seen(&self) -> bool {
        let wanted = self.in_effect().view.shown != View::Off;
        wanted && self.views.load(Ordering::Relaxed) > 0
    }

    /// Whether the user can see Riggy: not while the last view takes its leave and the next one still starts.
    fn is_in_sight(&self) -> bool {
        let stage = self.in_effect().view.stage();
        self.seen() && *self.last_stage.lock().unwrap() == stage
    }

    /// Whether the user can see Riggy now or in a moment.
    fn is_coming_in_sight(&self) -> bool {
        let asked = *self.view_asked.lock().unwrap();
        self.is_in_sight() || asked.is_some_and(|since| since.elapsed() < VIEW_START)
    }

    /// Shows Riggy there, also if its view has crashed meanwhile.
    pub fn show(&self, view: View) {
        self.change_settings(|settings| settings.view.shown = view);
        if view != View::Off {
            self.change_sleep(|sleep, _| sleep.wake());
        }
        self.run_view(self.in_effect().view.stage());
    }

    fn run_view(&self, stage: Option<Stage>) {
        *self.view_asked.lock().unwrap() = stage.map(|_| Instant::now());
        self.view.run(stage);
    }

    /// Puts Riggy to sleep if there is something to see or hear of it, and wakes it otherwise.
    pub fn toggle_sleep(&self) {
        let has_voice = |settings: &Settings| settings.speech.have_voice(&self.server.state());
        if self.seen() || has_voice(&self.in_effect()) {
            self.fall_asleep();
            return;
        }
        let settings = self.settings();
        let view = if settings.view.shown == View::Off && !has_voice(&settings) {
            // With both switched off a click would do nothing.
            *self.last_view.lock().unwrap()
        } else {
            settings.view.shown
        };
        self.change_sleep(|sleep, _| sleep.wake());
        self.show(view);
    }

    /// Riggy falls silent and is not shown any more until something wakes it. The settings stay.
    pub fn fall_asleep(&self) {
        self.change_sleep(|sleep, _| sleep.fall_asleep());
    }

    pub fn is_asleep(&self) -> bool {
        self.sleep.lock().unwrap().is_deep()
    }

    /// Goes if the user has said goodbye and nobody needs Riggy any more.
    pub fn take_leave(&self) {
        self.change_sleep(|sleep, _| {
            let is_free = || self.sessions.lock().unwrap().are_quiet(FAREWELL);
            if sleep.is_leaving() && self.speech.is_silent() && is_free() {
                sleep.fall_asleep();
            }
        });
    }

    /// Wakes or goes if that is what the agent's message means.
    fn heed(&self, agent: AgentId, state: AgentState, visit: Option<Visit>) {
        let is_new = !self.sessions.lock().unwrap().is_at_work(agent);
        self.change_sleep(|sleep, settings| sleep.hear(&settings.start, state, visit, is_new));
    }

    fn change_sleep(&self, change: impl FnOnce(&mut Sleep, &Settings)) {
        let settings = self.settings.lock().unwrap();
        let mut sleep = self.sleep.lock().unwrap();
        let (was_deep, before) = (sleep.is_deep(), sleep.in_effect(&settings));
        change(&mut sleep, &settings);
        if sleep.is_deep() != was_deep {
            self.audience.tell(&Event::Asleep(sleep.is_deep()));
            self.act(&before, &sleep.in_effect(&settings));
        }
    }

    /// Shows the settings: on their monitor if Riggy is shown in the room, otherwise in a window.
    pub fn open_settings(&self) {
        // A window that is open already comes to the front.
        self.audience.tell(&Event::OpenSettings);
        self.tell_words(self.settings().speech.model);
        let view = self.in_effect().view;
        if view.shown.is_room() {
            *self.settings_asked.lock().unwrap() = Some(Instant::now());
            // It may have crashed meanwhile.
            self.run_view(view.stage());
        } else {
            self.view.open_settings();
        }
    }

    /// Whether there is a browser for the agents that the user can look at.
    pub fn has_browser(&self) -> bool {
        let offer = self.offer.lock().unwrap();
        let in_use = offer.browser.as_ref().and_then(|choices| choices.in_use());
        in_use.is_some_and(|key| key != agent_browser::NONE)
    }

    /// Finds out what there is to choose about the agents' browser, which takes a moment.
    pub fn look_for_browsers(&self) {
        let choices = self.browser.choices(&self.settings().browser).ok();
        self.change_offer(|offer| offer.browser = choices);
    }

    /// Changes something about the agents' browser.
    pub fn change_browser(&self, change: &BrowserChange) {
        if let Err(reason) = self.browser.change(&self.settings().browser, change) {
            self.complain(reason);
            // Whoever wanted it shows it already.
            let offer = self.offer.lock().unwrap().clone();
            self.audience.tell(&Event::Offer(Box::new(offer)));
        }
        self.look_for_browsers();
    }

    /// Brings the agents' browser to the front, which takes seconds if it does not run.
    pub fn show_browser(&self) {
        if let Err(reason) = self.browser.show(&self.settings().browser, None) {
            self.complain(format!("The agent browser does not open: {reason}"));
        }
    }

    /// Tells the agent about these servers with its own command, and the audience what became of it.
    pub fn enter(&self, agent: AgentProgram, servers: &[McpServer]) {
        let starts = self.servers();
        let name = agent.name();
        let mut kept = Vec::new();
        for &server in servers {
            match self.agents.enter(agent, server, starts.start(server)) {
                Ok(Entered::Added) => {}
                Ok(Entered::WasThere) => kept.push(server.name()),
                Err(reason) => {
                    let outcome = format!("This did not work: {reason}");
                    return self.audience.tell(&Event::Entered { agent, outcome });
                }
            }
        }
        let outcome = if kept.is_empty() {
            format!("{name} knows Riggy now. Start it anew.")
        } else {
            format!(
                "{name} already had an entry for {}, which stays as it is.",
                kept.join(" and ")
            )
        };
        self.audience.tell(&Event::Entered { agent, outcome });
    }

    /// Whether the user can choose a room.
    pub fn has_room(&self) -> bool {
        self.view.has_room()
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

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// How agents start its MCP servers.
    pub fn servers(&self) -> Servers {
        self.offer.lock().unwrap().servers.clone()
    }

    /// The settings as they count now: while Riggy sleeps, it is neither heard nor shown.
    pub fn in_effect(&self) -> Settings {
        let settings = self.settings.lock().unwrap();
        self.sleep.lock().unwrap().in_effect(&settings)
    }

    /// Changes the settings, keeps them and acts on them.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.lock().unwrap();
        let before = settings.clone();
        change(&mut settings);
        *settings = possible(settings.clone(), self.view.as_ref());
        if *settings != before {
            self.keep(&settings);
            self.adapt(&before, &settings);
        }
    }

    /// Takes over what the user has changed in the file. While it cannot be read, everything stays as it is.
    pub fn read_settings(&self) {
        let mut settings = self.settings.lock().unwrap();
        let Ok(read) = self.store.settings() else {
            return;
        };
        let known = std::mem::replace(&mut *self.stored.lock().unwrap(), read.clone());
        if read != known {
            let read = possible(read, self.view.as_ref());
            let before = std::mem::replace(&mut *settings, read);
            self.adapt(&before, &settings);
        }
    }

    /// Changes the word list of the present voice model and keeps it.
    pub fn change_word(&self, change: &WordChange) {
        let model = self.settings().speech.model;
        if let Err(err) = self.store.change_word(model, change) {
            self.audience.tell(&Event::Trouble(err));
        }
        // Also after a mistake, so that nobody shows what was not kept.
        self.tell_words(model);
    }

    fn tell_words(&self, model: VoiceModel) {
        self.audience.tell(&Event::Words(self.store.words(model)));
    }

    /// Tells the audience what has changed since it was told last without the user doing anything in Riggy.
    pub fn look_around(&self) {
        let speech = self.settings().speech;
        self.change_offer(|offer| {
            offer.server = self.server.state();
            offer.voices = self.server.voices();
            offer.voice_files = self.download.files(&speech);
            offer.has_room = self.view.has_room();
            offer.agents = self.agents.installed();
        });
    }

    /// The user's skills as they are now.
    pub fn skills(&self) -> Vec<Skill> {
        self.agent_files.skills(self.settings().skills.folder())
    }

    /// Brings the sections with rules up to date, which depend on the settings and the skills. One that the user does not want any more is taken out.
    pub fn look_after_rules(&self) {
        let mut kept = self.rules.lock().unwrap();
        let settings = self.settings();
        let skills = if settings.hand_out_skills() {
            self.agent_files.skills(settings.skills.folder())
        } else {
            Vec::new()
        };
        let mut trouble = Vec::new();
        for agent in AgentProgram::ALL {
            let file = settings.rules.file(agent);
            if let Some(before) = kept.remove(&agent).filter(|it| Some(&**it) != file)
                && let Err(reason) = self.agent_files.keep_section(&before, None)
            {
                self.complain(reason);
            }
            if let Some(file) = file {
                let section = rules::section(agent, &settings, &skills);
                match self.agent_files.keep_section(file, Some(&section)) {
                    Ok(()) => drop(kept.insert(agent, file.into())),
                    Err(reason) => trouble.push((agent, reason)),
                }
            }
        }
        self.change_offer(|offer| {
            offer.skills = skills.iter().map(Skill::outline).collect();
            offer.rules_trouble = trouble;
        });
    }

    fn change_offer(&self, change: impl FnOnce(&mut Offer)) {
        let mut offer = self.offer.lock().unwrap();
        let told = offer.clone();
        change(&mut offer);
        if *offer != told {
            self.audience.tell(&Event::Offer(Box::new(offer.clone())));
        }
    }

    /// Gets the voice model that the settings name.
    pub fn download_voice(&self) {
        self.download.start(&self.settings().speech);
        self.look_around();
    }

    pub fn stop_download(&self) {
        self.download.stop();
        self.look_around();
    }

    fn keep(&self, settings: &Settings) {
        match self.store.keep(settings) {
            Ok(()) => *self.stored.lock().unwrap() = settings.clone(),
            Err(err) => self.complain(err),
        }
    }

    /// Something the user wanted did not work.
    pub fn complain(&self, reason: String) {
        eprintln!("riggy: {reason}");
        self.audience.tell(&Event::Trouble(reason));
    }

    /// Acts on the difference between the settings. Whatever the user switches on wakes Riggy.
    fn adapt(&self, before: &Settings, settings: &Settings) {
        let mut sleep = self.sleep.lock().unwrap();
        let in_effect = sleep.in_effect(before);
        let is_heard = settings.speech.on && !before.speech.on;
        let is_shown = settings.view.shown != View::Off && before.view.shown == View::Off;
        if sleep.is_deep() && (is_heard || is_shown) {
            sleep.wake();
            self.audience.tell(&Event::Asleep(false));
        }
        if settings != before {
            let settings = Box::new(settings.clone());
            self.audience.tell(&Event::Settings(settings));
        }
        if settings.speech.model != before.speech.model {
            self.tell_words(settings.speech.model);
        }
        if settings.view.shown != before.view.shown {
            *self.last_view.lock().unwrap() = if settings.view.shown == View::Off {
                before.view.shown
            } else {
                settings.view.shown
            };
        }
        self.act(&in_effect, &sleep.in_effect(settings));
        if settings.start.at_login != before.start.at_login
            && let Err(err) = self.autostart.set(settings.start.at_login)
        {
            self.complain(err);
        }
    }

    /// Speaks and shows Riggy as these settings want it, which count from now on instead of those before.
    fn act(&self, before: &Settings, settings: &Settings) {
        if settings.speech != before.speech {
            if !settings.speech.on {
                self.speech.clear();
            }
            self.server.adapt(&settings.speech);
        }
        if settings.view.stage() != before.view.stage() {
            self.run_view(settings.view.stage());
        }
    }

    pub fn server_state(&self) -> ServerState {
        self.server.state()
    }

    /// Shows Riggy in this state, or idle, until an agent speaks.
    pub fn try_out(&self, state: Option<AgentState>) {
        self.change_sessions(|sessions| sessions.try_out(state));
    }

    /// Becomes idle when an agent has finished or asked something a while ago.
    pub fn calm_down(&self) {
        self.change_sessions(Sessions::let_rest);
    }

    /// The user has closed the bubble with this text.
    pub fn dismiss(&self, text: &Spoken) {
        self.speech.drop(text);
        self.change_sessions(|sessions| sessions.dismiss(text));
    }

    /// Speaks a text that comes from no agent. The receiver ends when the text has been played.
    pub fn say(&self, text: &str, language: Language) -> Result<Receiver<()>, Silence> {
        let (waiting, played) = mpsc::channel();
        self.speak(None, None, text, language, Some(waiting))?;
        Ok(played)
    }

    /// Plays a sample of the selected agent's voice from the settings.
    pub fn listen(
        &self,
        agent: AgentProgram,
        text: &str,
        language: Language,
    ) -> Result<(), Silence> {
        self.speak(None, Some(agent.name()), text, language, None)
    }

    /// Says again what an agent has said last, and shows its state again. The receiver ends when the text has been played, or at once if the user can only read it.
    pub fn repeat(&self) -> Result<Receiver<()>, Silence> {
        if self.is_asleep() {
            return Err(Silence::Asleep);
        }
        let mut last = None;
        self.change_sessions(|sessions| last = sessions.repeat());
        let Last { session, language } = last.ok_or(Silence::NothingYet)?;
        let (waiting, played) = mpsc::channel();
        match self.speak(
            Some(session.id),
            Some(&session.name),
            &session.text,
            language,
            Some(waiting),
        ) {
            Err(silence) if !self.can_be_read() => Err(silence),
            _ => Ok(played),
        }
    }

    /// Speaks what an agent says, and tells whether the user gets it, in whatever way.
    fn deliver(&self, agent: (AgentId, &str), text: &str, language: Language) -> Answer {
        let silence = match self.speak(Some(agent.0), Some(agent.1), text, language, None) {
            Ok(()) => return Answer::Delivered,
            Err(silence) => silence,
        };
        if self.can_be_read() {
            return Answer::Delivered;
        }
        Answer::NotDelivered(match silence {
            Silence::NoWord => Some(silence.to_string()),
            // That is up to the user.
            Silence::Asleep | Silence::Off | Silence::NoVoice(_) | Silence::NothingYet => None,
        })
    }

    /// Whether the user sees what the agents say, now or in a moment.
    fn can_be_read(&self) -> bool {
        self.in_effect().show_texts(&self.server.state()) && self.is_coming_in_sight()
    }

    fn speak(
        &self,
        agent: Option<AgentId>,
        program: Option<&str>,
        text: &str,
        language: Language,
        waiting: Option<mpsc::Sender<()>>,
    ) -> Result<(), Silence> {
        let settings = self.in_effect();
        let speech = &settings.speech;
        if !speech.on {
            return Err(if self.is_asleep() {
                Silence::Asleep
            } else {
                Silence::Off
            });
        }
        if let ServerState::Failed(reason) = self.server.state() {
            return Err(Silence::NoVoice(reason));
        }
        let mut words = self.store.words(speech.model);
        let mut words = words.remove(&language).unwrap_or_default();
        if speech.default_words {
            let defaults = self.store.default_words(speech.model).remove(&language);
            words = with_defaults(words, defaults.unwrap_or_default());
        }
        let spoken = spoken_text(text, language, &words);
        if spoken.is_empty() {
            return Err(Silence::NoWord);
        }
        self.speech.add(Speech {
            program: program.map(str::to_owned),
            spoken: Spoken {
                agent,
                text: text.into(),
            },
            utterance: Utterance {
                text: spoken,
                language,
                voice: settings
                    .voice(program.and_then(AgentProgram::named))
                    .name
                    .clone(),
            },
            waiting,
        });
        Ok(())
    }

    /// Changes the sessions and tells the views what has changed for them.
    fn change_sessions(&self, change: impl FnOnce(&mut Sessions)) {
        let is_in_sight = self.is_in_sight();
        let mut sessions = self.sessions.lock().unwrap();
        let before = sessions.programs();
        let old_contents = sessions.contents(&before);
        change(&mut sessions);
        if is_in_sight {
            sessions.see();
        }
        let present = sessions.programs();
        let contents = sessions.contents(&present);
        if present != before {
            self.audience.tell(&Event::Shown(present));
        }
        if contents != old_contents {
            self.audience.tell(&Event::Monitors(contents));
        }
    }
}

/// Why a text is not spoken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Silence {
    Asleep,
    /// The user wants no speech.
    Off,
    /// And why.
    NoVoice(String),
    /// Nothing in the text can be spoken.
    NoWord,
    /// There is nothing to repeat.
    NothingYet,
}

impl fmt::Display for Silence {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Asleep => {
                f.write_str("Riggy is asleep. A click on its icon in the panel wakes it.")
            }
            Self::Off => f.write_str("Speech is switched off."),
            Self::NoVoice(reason) => write!(f, "Riggy has no voice: {reason}."),
            Self::NoWord => f.write_str("There is no word in the text."),
            Self::NothingYet => f.write_str("No agent has said anything since Riggy was started."),
        }
    }
}

/// The settings, with the mascot instead of a room that is not there.
fn possible(mut settings: Settings, view: &dyn ViewProgram) -> Settings {
    if settings.view.shown.is_room() && !view.has_room() {
        settings.view.shown = View::Mascot;
    }
    settings
}

fn shown_or_mascot(view: View) -> View {
    if view == View::Off {
        View::Mascot
    } else {
        view
    }
}

impl AgentEvents for Riggy {
    fn spoke(&self, agent: &Caller, message: Message) -> Answer {
        self.heed(agent.id, message.state, message.user);
        self.change_sessions(|sessions| sessions.spoke(agent, &message));
        self.deliver((agent.id, &agent.name), &message.text, message.language)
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
        self.heed(id, state, None);
        self.change_sessions(|sessions| id = sessions.showed(agent, &page));
        Ok(self.deliver((id, &agent.name), &page.text, page.language))
    }

    fn last_said(&self, agent: &Caller) -> Option<Said> {
        self.sessions.lock().unwrap().last_said(agent)
    }

    fn helps(&self, agent: &Caller, state: AgentState, text: String) {
        self.heed(agent.id, state, None);
        self.change_sessions(|sessions| sessions.helped(agent, state, &text));
    }

    fn left(&self, agent: AgentId) {
        self.change_sessions(|sessions| sessions.left(agent));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::time::Duration;

    use riggy_domain::agent::PageReason;
    use riggy_domain::agent_browser::InstalledBrowser;
    use riggy_domain::settings::{Bubbles, VoiceSettings, Words};
    use riggy_domain::skills::SkillUse;
    use riggy_domain::speech::{Delivery, VoiceEffect, VoiceFiles};

    use super::*;
    use crate::fakes::{
        FakeAgentFiles, FakeAgents, FakeBrowser, FakeDownload, FakeOthers, FakeServer, FakeSound,
        FakeStore, FakeSwitch,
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
                browser: Box::new(browser.clone()),
                agents: Box::new(FakeAgents),
                agent_files: Box::new(files.clone()),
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
        }
    }

    #[test]
    fn a_section_with_rules_follows_the_settings_and_goes_with_them() {
        let scene = scene(false);
        let files = || scene.files.0.lock().unwrap().clone();
        scene.riggy.look_after_rules();
        assert!(files().is_empty());
        let events = scene.riggy.settings_joined();

        scene.riggy.change_settings(|s| s.rules.codex.on = true);
        scene.riggy.look_after_rules();
        let usual = riggy_domain::rules::RulesSettings::CODEX;
        assert!(files()[usual].contains("`riggy`"));
        let offers = || {
            let offers = events.try_iter().filter_map(|event| match event {
                Event::Offer(offer) => Some(offer),
                _ => None,
            });
            offers.last().unwrap()
        };
        assert_eq!(offers().skills[0].name, "talk");

        scene.riggy.change_settings(|s| {
            s.rules.codex.path = "elsewhere".into();
            s.skills.uses = [("talk".into(), SkillUse::Always)].into();
        });
        scene.riggy.look_after_rules();
        assert!(!files().contains_key(usual));
        assert!(files()["elsewhere"].contains("Be brief."));

        scene
            .riggy
            .change_settings(|s| s.rules.codex.path = "broken".into());
        scene.riggy.look_after_rules();
        assert!(files().is_empty());
        assert_eq!(offers().rules_trouble.len(), 1);
        scene.riggy.change_settings(|s| s.rules.codex.on = false);
        scene.riggy.look_after_rules();
        let offer = offers();
        assert!(offer.rules_trouble.is_empty() && offer.skills.is_empty());
    }

    #[test]
    fn the_user_learns_what_became_of_an_entry() {
        let scene = scene(false);
        let events = scene.riggy.settings_joined();
        let outcome = |agent, servers: &[McpServer]| {
            scene.riggy.enter(agent, servers);
            let last = events.try_iter().last();
            let Some(Event::Entered { outcome, .. }) = last else {
                panic!("{last:?}");
            };
            outcome
        };
        let (speaking, browsing) = (McpServer::Speaking, McpServer::Browsing);
        assert_eq!(
            outcome(AgentProgram::ClaudeCode, &[speaking]),
            "Claude Code knows Riggy now. Start it anew."
        );
        assert_eq!(
            outcome(AgentProgram::ClaudeCode, &[speaking, browsing]),
            "Claude Code already had an entry for riggy-browser, which stays as it is."
        );
        assert_eq!(
            outcome(AgentProgram::Codex, &[speaking]),
            "This did not work: no"
        );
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

    #[test]
    fn other_programs_are_quiet_until_the_last_text_has_been_spoken() {
        let scene = scene(true);
        let quiet = Settings::default().speech.dimming();
        let wishes = |count: usize| {
            while scene.others.0.lock().unwrap().len() < count {
                std::thread::sleep(Duration::from_millis(5));
            }
            scene.others.0.lock().unwrap().clone()
        };
        let events = scene.riggy.view_joined();
        scene.riggy.spoke(&codex(), message("First"));
        scene.riggy.spoke(&codex(), message("Second"));
        for count in 1..=2 {
            assert_eq!(wishes(count), vec![quiet; count]);
            let text = std::iter::repeat_with(|| speaking(&events))
                .flatten()
                .next();
            scene.riggy.dismiss(&text.unwrap());
        }
        assert_eq!(wishes(3), [quiet, quiet, None]);
        scene.riggy.change_settings(|s| s.speech.dim_others = false);
        scene.riggy.spoke(&codex(), message("Third"));
        assert_eq!(wishes(4)[3], None);
    }

    #[test]
    fn a_page_is_opened_before_the_user_is_told() {
        let scene = scene(false);
        let page = |url: &str| Page {
            url: url.into(),
            reason: PageReason::SignIn,
            text: "Please sign in".into(),
            language: Language::English,
        };
        let broken = scene.riggy.shows(&codex(), page("https://broken.org"));
        assert_eq!(broken, Err("the browser is broken".into()));
        assert_eq!(scene.riggy.present(), None);
        let answer = scene.riggy.shows(&codex(), page("https://example.org"));
        assert_eq!(answer, Ok(Answer::Delivered));
        assert_eq!(*scene.browser.0.lock().unwrap(), ["https://example.org"]);
        assert_eq!(scene.riggy.present().unwrap().state, AgentState::Question);
    }

    #[test]
    fn the_browser_for_agents_can_be_changed() {
        let scene = scene(false);
        let edge = InstalledBrowser {
            key: "edge".into(),
            name: "Microsoft Edge".into(),
        };
        scene.browser.1.lock().unwrap().browsers = vec![edge];
        assert!(!scene.riggy.has_browser());
        scene.riggy.look_for_browsers();
        assert!(scene.riggy.has_browser());

        let events = scene.riggy.settings_joined();
        let offered = || {
            let offers = events.try_iter().filter_map(|event| match event {
                Event::Offer(offer) => Some(offer.browser.unwrap()),
                _ => None,
            });
            offers.collect::<Vec<_>>()
        };
        assert_eq!(offered().len(), 1);
        let none = BrowserChange::Use(agent_browser::NONE.into());
        scene.riggy.change_browser(&none);
        assert!(!scene.riggy.has_browser());
        assert_eq!(offered()[0].in_use(), Some(agent_browser::NONE));
        // A switch that did not work has to turn back.
        scene
            .riggy
            .change_browser(&BrowserChange::HideFromTaskbar(true));
        assert_eq!(offered().len(), 1);
    }

    /// The next event about speech.
    fn speaking(events: &Receiver<Event>) -> Option<Spoken> {
        loop {
            if let Event::Speaking { spoken, .. } =
                events.recv_timeout(Duration::from_secs(5)).unwrap()
            {
                return spoken;
            }
        }
    }

    #[test]
    fn texts_are_written_out_and_spoken_one_after_the_other() {
        let Scene { riggy, server, .. } = scene(false);
        let events = riggy.view_joined();
        assert_eq!(
            riggy.spoke(&codex(), message("`GIF` v1.0")),
            Answer::Delivered
        );
        let played = riggy.say("Second", Language::German).unwrap();
        assert!(played.recv_timeout(Duration::from_secs(5)).is_err());

        let first = speaking(&events).unwrap();
        assert_eq!(
            (first.agent, first.text.as_str()),
            (Some(AgentId(1)), "`GIF` v1.0")
        );
        assert_eq!(speaking(&events), None);
        assert_eq!(speaking(&events).unwrap().agent, None);
        let said: Vec<String> = server
            .said
            .lock()
            .unwrap()
            .iter()
            .map(|u| u.text.clone())
            .collect();
        assert_eq!(said, ["jiff version one point zero.", "Second."]);
    }

    #[test]
    fn speech_uses_the_users_voice_and_effect_for_each_program() {
        let Scene {
            riggy,
            server,
            deliveries,
            ..
        } = scene(false);
        let claude = VoiceSettings {
            name: "ryan".into(),
            tempo: 1.5,
            effect: VoiceEffect::Tinny,
            ..VoiceSettings::default()
        };
        let codex_voice = VoiceSettings {
            name: "aiden".into(),
            tempo: 1.1,
            effect: VoiceEffect::Radio,
            ..VoiceSettings::default()
        };
        riggy.change_settings(|settings| {
            settings
                .agent_voices
                .insert(AgentProgram::ClaudeCode, claude.clone());
            settings
                .agent_voices
                .insert(AgentProgram::Codex, codex_voice.clone());
        });
        let claude_caller = Caller {
            id: AgentId(2),
            name: AgentProgram::ClaudeCode.name().into(),
            ancestors: vec![200],
        };
        assert_eq!(
            riggy.spoke(&claude_caller, message("First")),
            Answer::Delivered
        );
        assert_eq!(riggy.spoke(&codex(), message("Second")), Answer::Delivered);
        assert_eq!(
            riggy.repeat().unwrap().recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        riggy
            .listen(AgentProgram::ClaudeCode, "Sample", Language::English)
            .unwrap();
        assert_eq!(
            riggy
                .say("From the user", Language::English)
                .unwrap()
                .recv_timeout(Duration::from_secs(5)),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        let utterances = server.said.lock().unwrap();
        let voices: Vec<_> = utterances.iter().map(|u| u.voice.as_str()).collect();
        assert_eq!(voices, ["ryan", "aiden", "aiden", "ryan", "serena"]);
        assert_eq!(
            *deliveries.lock().unwrap(),
            [
                claude.delivery(),
                codex_voice.delivery(),
                codex_voice.delivery(),
                claude.delivery(),
                VoiceSettings::default().delivery(),
            ]
        );
    }

    #[test]
    fn speech_keeps_its_program_even_when_the_agent_leaves() {
        let Scene { riggy, .. } = scene(true);
        let events = riggy.view_joined();
        let claude = Caller {
            id: AgentId(2),
            name: "Claude Code".into(),
            ancestors: vec![200],
        };
        let next = || events.recv_timeout(Duration::from_secs(5)).unwrap();
        riggy.spoke(&codex(), message("First"));
        riggy.spoke(&claude, message("Second"));
        let start = |name: &str| loop {
            match next() {
                Event::Speaking {
                    program,
                    spoken,
                    already_playing: false,
                } => {
                    assert_eq!(program.as_deref(), Some(name));
                    return spoken.unwrap();
                }
                Event::Loudness { .. } => panic!("a measurement came outside its text"),
                _ => {}
            }
        };
        let end = |name: &str, text: &Spoken| {
            riggy.dismiss(text);
            let mut heard = false;
            loop {
                match next() {
                    Event::Loudness { program, moment } => {
                        assert_eq!(program.as_deref(), Some(name));
                        assert_eq!(moment.level, 0.5);
                        heard = true;
                    }
                    Event::Speaking {
                        program,
                        spoken,
                        already_playing: false,
                    } => {
                        assert!(heard && spoken.is_none());
                        assert_eq!(program.as_deref(), Some(name));
                        break;
                    }
                    _ => {}
                }
            }
        };
        let first = start("Codex");
        assert_eq!(first.text, "First");
        // Another watcher joins while the second text is still waiting.
        let late = riggy.settings_joined();
        let shown = late
            .try_iter()
            .find_map(|event| match event {
                Event::Shown(programs) => Some(programs),
                _ => None,
            })
            .unwrap();
        assert_eq!(shown.len(), 2);
        assert_eq!(shown[0].session.text, "Second");
        assert_eq!(shown[1].session.text, "First");
        assert!(
            late.try_iter()
                .any(|event| matches!(event, Event::Speaking {
            already_playing: true, spoken: Some(ref spoken), ..
        } if spoken == &first))
        );
        riggy.left(codex().id);
        end("Codex", &first);
        let second = start("Claude Code");
        assert_eq!(second.text, "Second");
        end("Claude Code", &second);
    }

    #[test]
    fn switching_speech_off_silences_everything_at_once() {
        let Scene {
            riggy,
            store,
            server,
            ..
        } = scene(true);
        let events = riggy.view_joined();
        riggy.spoke(&codex(), message("First"));
        riggy.spoke(&codex(), message("Second"));
        assert!(speaking(&events).is_some());
        riggy.change_settings(|settings| settings.speech.on = false);
        assert_eq!(speaking(&events), None);

        assert!(!store.settings.lock().unwrap().speech.on);
        assert_eq!(server.said.lock().unwrap().len(), 1);
        let mut third = message("Third");
        third.state = AgentState::Done;
        riggy.spoke(&codex(), third);
        assert_eq!(riggy.present().unwrap().state, AgentState::Done);
    }

    #[test]
    fn a_closed_bubble_ends_its_text_and_leaves_the_others() {
        let Scene { riggy, server, .. } = scene(true);
        let events = riggy.view_joined();
        let other = Caller {
            id: AgentId(2),
            ..codex()
        };
        riggy.spoke(&codex(), message("First"));
        riggy.spoke(&other, message("Second"));
        riggy.spoke(&codex(), message("Third"));
        let first = speaking(&events).unwrap();
        // The third one still waits.
        let third = Spoken {
            text: "Third".into(),
            ..first.clone()
        };
        riggy.dismiss(&third);
        let shown = events.try_iter().filter_map(|event| match event {
            Event::Shown(present) => present.into_iter().next(),
            _ => None,
        });
        let last = shown.last().unwrap();
        assert_eq!((last.session.text.as_str(), last.known), ("Third", true));
        riggy.dismiss(&first);
        assert_eq!(speaking(&events), None);
        let second = speaking(&events).unwrap();
        assert_eq!(second.text, "Second");
        riggy.dismiss(&second);
        assert_eq!(speaking(&events), None);
        riggy.say("The end", Language::English).unwrap();
        let end = speaking(&events).unwrap();
        assert_eq!(end.text, "The end");
        // The server is asked right after that is told, so only the end of the text shows that it was.
        riggy.dismiss(&end);
        assert_eq!(speaking(&events), None);
        assert_eq!(server.said.lock().unwrap().len(), 3);
    }

    #[test]
    fn the_user_hears_why_nothing_is_spoken() {
        let Scene { riggy, server, .. } = scene(false);
        let silence = |text: &str| riggy.say(text, Language::English).unwrap_err().to_string();
        assert_eq!(silence("🎉"), "There is no word in the text.");
        *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
        assert_eq!(silence("Hi"), "Riggy has no voice: the model is missing.");
        riggy.change_settings(|settings| settings.speech.on = false);
        assert_eq!(silence("Hi"), "Speech is switched off.");
    }

    #[test]
    fn the_last_message_is_spoken_and_shown_again() {
        let Scene { riggy, server, .. } = scene(false);
        assert_eq!(riggy.repeat().unwrap_err(), Silence::NothingYet);
        let message = Message {
            language: Language::German,
            state: AgentState::Question,
            ..message("Hallo")
        };
        riggy.spoke(&codex(), message);
        // What the user has Riggy say is no message of an agent.
        let played = riggy.say("Hi", Language::English).unwrap();
        assert!(played.recv().is_err());
        let events = riggy.view_joined();
        assert!(riggy.repeat().unwrap().recv().is_err());
        let said = server.said.lock().unwrap().last().cloned().unwrap();
        assert_eq!(
            (said.text.as_str(), said.language),
            ("Hallo.", Language::German)
        );
        let shown = |events: &Receiver<Event>| {
            let shown = events.try_iter().filter_map(|event| match event {
                Event::Shown(programs) => programs
                    .first()
                    .map(|present| (present.session.state, present.known)),
                _ => None,
            });
            shown.last()
        };
        assert_eq!(shown(&events), Some((AgentState::Question, false)));
        // Without a voice it can still be read.
        riggy.change_settings(|settings| settings.speech.on = false);
        riggy.show(View::Window);
        events.try_iter().for_each(drop);
        assert!(riggy.repeat().is_ok());
        assert_eq!(shown(&events), Some((AgentState::Question, false)));
        riggy.show(View::Off);
        assert_eq!(riggy.repeat().unwrap_err(), Silence::Off);
        riggy.fall_asleep();
        assert_eq!(riggy.repeat().unwrap_err(), Silence::Asleep);
    }

    #[test]
    fn an_agent_hears_whether_the_user_gets_its_text() {
        let Scene { riggy, server, .. } = scene(false);
        let answer = |text: &str| riggy.spoke(&codex(), message(text));
        let choose = |shown, bubbles| {
            riggy.show(shown);
            riggy.change_settings(|settings| settings.view.mascot.bubbles = bubbles);
        };
        let wordless = Answer::NotDelivered(Some("There is no word in the text.".into()));
        // Heard.
        choose(View::Off, Bubbles::Never);
        assert_eq!(answer("Hi"), Answer::Delivered);
        assert_eq!(answer("🎉"), wordless);
        // Read, also where the view still starts.
        choose(View::Mascot, Bubbles::WithoutVoice);
        assert_eq!(answer("🎉"), wordless);
        *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
        assert_eq!(answer("Hi"), Answer::Delivered);
        riggy.change_settings(|settings| settings.speech.on = false);
        assert_eq!(answer("Hi"), Answer::Delivered);
        choose(View::Window, Bubbles::Never);
        assert_eq!(answer("Hi"), Answer::Delivered);
        // Neither.
        choose(View::Mascot, Bubbles::Never);
        assert_eq!(answer("Hi"), Answer::NotDelivered(None));
        choose(View::Off, Bubbles::Always);
        assert_eq!(answer("Hi"), Answer::NotDelivered(None));
    }

    #[test]
    fn nobody_reads_what_a_crashed_view_would_show() {
        let Scene { riggy, .. } = scene(false);
        riggy.change_settings(|settings| settings.speech.on = false);
        let _events = riggy.view_joined();
        let long_ago = Instant::now().checked_sub(VIEW_START);
        *riggy.view_asked.lock().unwrap() = long_ago;
        assert_eq!(riggy.spoke(&codex(), message("Hi")), Answer::Delivered);
        riggy.view_left();
        let answer = riggy.spoke(&codex(), message("Hi"));
        assert_eq!(answer, Answer::NotDelivered(None));
    }

    #[test]
    fn a_click_sends_riggy_to_sleep_and_wakes_it() {
        let Scene {
            riggy,
            store,
            view,
            server,
            ..
        } = scene(false);
        assert_eq!(view.last(), Some(true));
        riggy.show(View::Window);
        let events = riggy.view_joined();
        riggy.toggle_sleep();
        assert_eq!(view.last(), Some(false));
        assert_eq!(riggy.server_state(), ServerState::Off);
        assert!(!riggy.seen());
        // The settings stay.
        assert_eq!(store.settings.lock().unwrap().view.shown, View::Window);
        assert!(store.settings.lock().unwrap().speech.on);
        let slept = |event| matches!(event, Event::Asleep(true));
        assert!(events.try_iter().any(slept));
        riggy.view_left();
        riggy.toggle_sleep();
        assert_eq!(view.last(), Some(true));
        assert_eq!(riggy.server_state(), ServerState::Ready);
        // A voice alone is put to sleep too.
        riggy.show(View::Off);
        riggy.toggle_sleep();
        assert_eq!(riggy.server_state(), ServerState::Off);
        riggy.toggle_sleep();
        assert_eq!(riggy.server_state(), ServerState::Ready);
        assert_eq!(riggy.settings().view.shown, View::Off);
        // If nothing is switched on, or the voice does not work, a click brings the last view.
        *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
        riggy.toggle_sleep();
        assert_eq!(riggy.settings().view.shown, View::Window);
    }

    #[test]
    fn what_the_user_switches_on_wakes_riggy() {
        let Scene { riggy, .. } = scene(false);
        let is_awake_after = |change: fn(&mut Settings)| {
            riggy.fall_asleep();
            riggy.change_settings(change);
            !riggy.is_asleep()
        };
        assert!(!is_awake_after(|settings| settings.speech.on = false));
        assert!(is_awake_after(|settings| settings.speech.on = true));
        assert!(!is_awake_after(|settings| settings.speech.voice.tempo = 1.5));
        assert!(!is_awake_after(|settings| settings.view.shown = View::Off));
        assert!(is_awake_after(|settings| settings.view.shown = View::Mascot));
        riggy.fall_asleep();
        riggy.show(View::Mascot);
        assert!(!riggy.is_asleep());
        riggy.fall_asleep();
        assert_eq!(
            riggy.say("Hi", Language::English).err(),
            Some(Silence::Asleep)
        );
    }

    #[test]
    fn riggy_comes_with_a_greeting_and_goes_with_a_farewell() {
        let Scene { store, .. } = scene(false);
        store.settings.lock().unwrap().start.with_agent = false;
        let Scene {
            riggy,
            view,
            server,
            ..
        } = started(store, false, true);
        assert_eq!(view.last(), Some(false));
        assert_eq!(riggy.server_state(), ServerState::Off);
        let say = |state, user| {
            let message = Message {
                state,
                user,
                ..message("Hi")
            };
            riggy.spoke(&codex(), message)
        };
        let working = AgentState::Working;
        assert_eq!(say(working, None), Answer::NotDelivered(None));
        assert_eq!(say(working, Some(Visit::Arrives)), Answer::Delivered);
        assert_eq!(view.last(), Some(true));
        assert_eq!(say(working, Some(Visit::Leaves)), Answer::Delivered);
        riggy.take_leave();
        assert!(!riggy.is_asleep(), "the agent still works");
        assert_eq!(say(AgentState::Done, None), Answer::Delivered);
        riggy.take_leave();
        assert!(!riggy.is_asleep(), "the user still reads");
        riggy.left(codex().id);
        let end = Instant::now() + Duration::from_secs(5);
        while !riggy.is_asleep() && Instant::now() < end {
            // It has to finish speaking first.
            riggy.take_leave();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(riggy.is_asleep());
        assert_eq!(server.said.lock().unwrap().len(), 3);
        assert_eq!(view.last(), Some(false));
    }

    #[test]
    fn another_place_shows_only_what_the_user_has_not_seen() {
        let Scene { riggy, .. } = scene(false);
        let is_known = |events: Receiver<Event>| {
            let mut shown = events.try_iter().filter_map(|event| match event {
                Event::Shown(present) => present.first().map(|present| present.known),
                _ => None,
            });
            shown.next()
        };
        let ask = |text: &str| {
            let state = AgentState::Question;
            riggy.spoke(
                &codex(),
                Message {
                    state,
                    ..message(text)
                },
            );
        };
        ask("Before any view");
        assert_eq!(is_known(riggy.view_joined()), Some(false));
        riggy.show(View::Window);
        assert_eq!(is_known(riggy.view_joined()), Some(true));
        riggy.view_left();
        riggy.show(View::Mascot);
        // The room takes its leave, the mascot still starts.
        ask("In between");
        assert_eq!(is_known(riggy.view_joined()), Some(false));
        riggy.view_left();
        ask("In sight");
        riggy.show(View::Window);
        assert_eq!(is_known(riggy.view_joined()), Some(true));
    }

    #[test]
    fn the_settings_open_in_the_room_or_in_a_window() {
        let Scene { riggy, view, .. } = scene(false);
        let opened = || view.2.load(Ordering::Relaxed);
        riggy.open_settings();
        assert_eq!(opened(), 1);
        riggy.show(View::Window);
        let asked = |events: &Receiver<Event>| {
            let asked = events
                .try_iter()
                .filter(|event| *event == Event::OpenSettings);
            asked.count()
        };
        // The room is still starting.
        riggy.open_settings();
        let events = riggy.view_joined();
        assert_eq!(asked(&events), 1);
        assert_eq!(asked(&riggy.view_joined()), 0);
        riggy.open_settings();
        assert_eq!(asked(&events), 1);
        assert_eq!(opened(), 1);
    }

    #[test]
    fn the_setup_opens_until_the_user_has_finished_it() {
        let store = Arc::new(FakeStore::default());
        let first = started(store.clone(), false, false);
        assert_eq!(first.view.2.load(Ordering::Relaxed), 1);
        first
            .riggy
            .change_settings(|settings| settings.set_up = true);
        let second = started(store, false, false);
        assert_eq!(second.view.2.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn everyone_hears_how_far_the_voice_is() {
        let Scene { riggy, .. } = scene(false);
        let events = riggy.settings_joined();
        riggy.download_voice();
        riggy.stop_download();
        let files: Vec<VoiceFiles> = events
            .try_iter()
            .filter_map(|event| match event {
                Event::Offer(offer) => Some(offer.voice_files),
                _ => None,
            })
            .collect();
        let coming = VoiceFiles::Coming { here: 1, whole: 2 };
        assert_eq!(
            files,
            [VoiceFiles::Missing(2), coming, VoiceFiles::Missing(2)]
        );
    }

    #[test]
    fn a_changed_word_counts_and_everyone_hears_of_it() {
        let Scene { riggy, server, .. } = scene(false);
        let events = riggy.settings_joined();
        riggy.change_word(&WordChange {
            language: Language::English,
            written: "nginx".into(),
            spoken: Some("engine X".into()),
        });
        let words = events.try_iter().filter_map(|event| match event {
            Event::Words(words) => Some(words),
            _ => None,
        });
        assert_eq!(words.last().unwrap()[&Language::English].len(), 2);
        let played = riggy.say("nginx", Language::English).unwrap();
        let _ = played.recv_timeout(Duration::from_secs(5));
        assert_eq!(server.said.lock().unwrap()[0].text, "engine X.");
    }

    #[test]
    fn each_voice_model_speaks_with_its_own_words() {
        let Scene {
            riggy,
            server,
            store,
            ..
        } = scene(false);
        let words = |sound: &str| {
            let words = BTreeMap::from([("NixOS".to_string(), sound.to_string())]);
            Words::from([(Language::English, words)])
        };
        *store.words[VoiceModel::Small as usize].lock().unwrap() = words("Nix O S");
        *store.default_words[VoiceModel::Large as usize]
            .lock()
            .unwrap() = words("Nix-OS");
        let events = riggy.view_joined();
        for model in [VoiceModel::Large, VoiceModel::Small] {
            riggy.change_settings(|settings| settings.speech.model = model);
            let played = riggy.say("NixOS", Language::English).unwrap();
            let _ = played.recv_timeout(Duration::from_secs(5));
        }
        let said = server.said.lock().unwrap();
        let texts: Vec<&str> = said.iter().map(|said| said.text.as_str()).collect();
        assert_eq!(texts, ["Nix-OS.", "Nix O S."]);
        // The settings show the list of the new model.
        let told = events.try_iter().filter_map(|event| match event {
            Event::Words(words) => Some(words),
            _ => None,
        });
        assert_eq!(told.last(), Some(words("Nix O S")));
    }

    #[test]
    fn the_default_words_count_unless_they_are_off() {
        let Scene {
            riggy,
            server,
            store,
            ..
        } = scene(false);
        let words = BTreeMap::from([("Geizhals".to_string(), "Gaizehals".to_string())]);
        *store.default_words[0].lock().unwrap() = Words::from([(Language::English, words)]);
        for is_on in [true, false] {
            riggy.change_settings(|settings| settings.speech.default_words = is_on);
            let played = riggy.say("Geizhals", Language::English).unwrap();
            let _ = played.recv_timeout(Duration::from_secs(5));
        }
        let said = server.said.lock().unwrap();
        let texts: Vec<&str> = said.iter().map(|said| said.text.as_str()).collect();
        assert_eq!(texts, ["Gaizehals.", "Geizhals."]);
    }

    #[test]
    fn without_a_room_the_mascot_is_shown() {
        let Scene {
            riggy, store, view, ..
        } = scene(false);
        view.take_room_away();
        riggy.show(View::Window);
        assert_eq!(riggy.settings().view.shown, View::Mascot);
        store.settings.lock().unwrap().view.shown = View::Window;
        riggy.read_settings();
        assert_eq!(riggy.settings().view.shown, View::Mascot);
    }

    #[test]
    fn a_view_that_crashes_changes_no_setting_and_can_be_started_again() {
        let Scene { riggy, view, .. } = scene(false);
        let events = riggy.view_joined();
        drop(events);
        riggy.view_left();
        assert_eq!(riggy.settings().view.shown, View::Mascot);
        let runs = view.0.lock().unwrap().len();
        riggy.show(View::Mascot);
        assert_eq!(view.0.lock().unwrap().len(), runs + 1);
    }

    #[test]
    fn edits_of_the_file_count_at_once() {
        let Scene {
            riggy,
            store,
            autostart,
            ..
        } = scene(false);
        riggy.read_settings();
        assert_eq!(autostart.0.lock().unwrap().len(), 1);
        store.settings.lock().unwrap().start.at_login = true;
        store.settings.lock().unwrap().speech.on = false;
        riggy.read_settings();
        assert_eq!(autostart.last(), Some(true));
        assert_eq!(riggy.server_state(), ServerState::Off);
    }
}
