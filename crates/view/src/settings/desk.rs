//! What lies between the controls and the core: the settings as the user sees them, and what the core has to learn. Without Godot's nodes, so that tests can look at it.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{Event, McpServer, Offer, Request, Servers};
use riggy_domain::packs::PackState;
use riggy_domain::search::PageState;
use riggy_domain::settings::{Settings, WordChange, Words};
use riggy_domain::speech::{ServerState, VoiceFiles};

/// While the user moves a slider, the core hears of it this often.
const SENDING: Duration = Duration::from_millis(80);
/// What the core reports waits until the user has left the controls alone for this long, or a slider would jump back to where it was.
const SETTLED: Duration = Duration::from_millis(600);

pub struct Desk {
    /// As the controls show them.
    settings: Settings,
    /// As the core knows them.
    known: Settings,
    /// What it has reported and nobody sees yet.
    news: Option<Settings>,
    words: Words,
    offer: Offer,
    /// What became of the entries that Riggy has made.
    entered: HashMap<(AgentProgram, McpServer), String>,
    /// The entry that the user looks at, the same on the page of every server.
    adds_to: usize,
    trouble: Option<String>,
    asleep: bool,
    touched: Option<Instant>,
    sent: Option<Instant>,
    requests: Vec<Request>,
    /// The controls show something else than what is written here.
    stale: bool,
    /// The core has told its settings.
    informed: bool,
}

impl Default for Desk {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            known: Settings::default(),
            news: None,
            words: Words::new(),
            offer: Offer {
                server: ServerState::Off,
                voices: Vec::new(),
                voice_files: VoiceFiles::Missing(0),
                search: PackState::default(),
                plugins: PackState::default(),
                reader: PackState::default(),
                search_page: PageState::default(),
                vpn_faults: Vec::new(),
                can_dim: false,
                servers: Servers::default(),
                wakes_codex: None,
                browser: None,
                agents: Vec::new(),
                skills: Vec::new(),
                rules_trouble: Vec::new(),
            },
            entered: HashMap::new(),
            adds_to: 0,
            trouble: None,
            asleep: false,
            touched: None,
            sent: None,
            requests: Vec::new(),
            stale: true,
            informed: false,
        }
    }
}

impl Desk {
    /// Whether the settings are those of the core and not the defaults.
    pub fn is_informed(&self) -> bool {
        self.informed
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn words(&self) -> &Words {
        &self.words
    }

    pub fn offer(&self) -> &Offer {
        &self.offer
    }

    /// What became of the entry of this server in this agent, if the user has asked for it.
    pub fn entered(&self, agent: AgentProgram, server: McpServer) -> Option<&str> {
        self.entered.get(&(agent, server)).map(String::as_str)
    }

    /// The number of the agent whose entry the user looks at.
    pub fn adds_to(&self) -> usize {
        self.adds_to
    }

    pub fn add_to(&mut self, agent: usize) {
        self.adds_to = agent;
        self.stale = true;
    }

    /// Riggy sleeps, so the settings do not count yet.
    pub fn is_asleep(&self) -> bool {
        self.asleep
    }

    /// The user changes something.
    pub fn change(&mut self, change: impl FnOnce(&mut Settings)) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings != before {
            self.touched = Some(Instant::now());
            self.stale = true;
        }
    }

    pub fn change_word(&mut self, change: WordChange) {
        self.ask(Request::Word(change));
    }

    /// Asks the core for something, which then knows every change made before.
    pub fn ask(&mut self, request: Request) {
        self.tell();
        self.requests.push(request);
    }

    pub fn hear(&mut self, event: &Event) {
        match event {
            Event::Settings(settings) => self.news = Some(settings.as_ref().clone()),
            Event::Words(words) => {
                self.words = words.clone();
                self.stale = true;
            }
            Event::Offer(offer) => {
                self.offer = offer.as_ref().clone();
                self.stale = true;
            }
            Event::Asleep { all, .. } => {
                self.asleep = *all;
                self.stale = true;
            }
            Event::Entered {
                agent,
                server,
                outcome,
            } => {
                self.entered.insert((*agent, *server), outcome.clone());
                self.stale = true;
            }
            Event::Trouble(reason) => self.trouble = Some(reason.clone()),
            _ => {}
        }
    }

    /// Something that has gone wrong since this was asked last.
    pub fn trouble(&mut self) -> Option<String> {
        self.trouble.take()
    }

    /// The controls show something else from now on, though nothing was changed.
    pub fn look_again(&mut self) {
        self.stale = true;
    }

    /// Whether the controls have to show something new since this was asked last.
    pub fn is_stale(&mut self) -> bool {
        let is_at_work = self.touched.is_some_and(|time| time.elapsed() < SETTLED);
        if !is_at_work
            && self.settings == self.known
            && let Some(news) = self.news.take()
        {
            self.settings = news.clone();
            self.known = news;
            self.informed = true;
            self.stale = true;
        }
        std::mem::take(&mut self.stale)
    }

    /// What the core has to learn now.
    pub fn requests(&mut self) -> Vec<Request> {
        if self.sent.is_none_or(|time| time.elapsed() >= SENDING) {
            self.tell();
        }
        std::mem::take(&mut self.requests)
    }

    fn tell(&mut self) {
        let changes = self.settings.changes_since(&self.known);
        if !changes.is_empty() {
            self.requests
                .extend(changes.into_iter().map(Request::Change));
            self.known = self.settings.clone();
            // It was reported before these changes.
            self.news = None;
            self.sent = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::settings::Change;

    use super::*;

    fn reported(tempo: f32) -> Event {
        let mut settings = Settings::default();
        settings.speech.voice.tempo = tempo;
        Event::Settings(Box::new(settings))
    }

    #[test]
    fn reports_of_the_core_do_not_disturb_the_user() {
        let mut desk = Desk::default();
        desk.hear(&reported(1.5));
        assert!(desk.is_stale());
        assert_eq!(desk.settings().speech.voice.tempo, 1.5);
        assert!(!desk.is_stale());

        desk.change(|settings| settings.speech.voice.tempo = 1.7);
        assert!(
            matches!(&desk.requests()[..], [Request::Change(Change::Speech(speech))] if speech.voice.tempo == 1.7)
        );
        desk.change(|settings| settings.speech.voice.tempo = 1.9);
        assert_eq!(desk.requests(), []);
        // The answer to the first change arrives during the second one.
        desk.hear(&reported(1.7));
        desk.is_stale();
        assert_eq!(desk.settings().speech.voice.tempo, 1.9);
        desk.ask(Request::Show(riggy_domain::settings::View::Off));
        assert_eq!(desk.requests().len(), 2);
    }
}
