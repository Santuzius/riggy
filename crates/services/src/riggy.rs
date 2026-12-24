//! The core: takes what the agents say, speaks it and tells the views what to show.

use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};

use riggy_domain::agent::{AgentId, Message};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Event};
use riggy_domain::ports::{AgentEvents, SettingsStore, SoundOutput, SpeechServer};
use riggy_domain::settings::Settings;
use riggy_domain::speech::{ServerState, Spoken, Utterance};

use crate::audience::Audience;
use crate::pronunciation::spoken_text;
use crate::sessions::Sessions;
use crate::speech::{Speech, SpeechQueue};

/// What Riggy works with, chosen where it starts.
pub struct Ports {
    pub store: Arc<dyn SettingsStore>,
    pub server: Arc<dyn SpeechServer>,
    pub sound: Box<dyn SoundOutput>,
}

pub struct Riggy {
    store: Arc<dyn SettingsStore>,
    server: Arc<dyn SpeechServer>,
    settings: Arc<Mutex<Settings>>,
    sessions: Mutex<Sessions>,
    audience: Arc<Audience>,
    speech: SpeechQueue,
}

impl Riggy {
    /// Riggy with the kept settings.
    pub fn started(ports: Ports) -> Arc<Self> {
        let settings = ports.store.settings().unwrap_or_else(|err| {
            eprintln!("riggy: {err}; starting with the defaults");
            Settings::default()
        });
        ports.server.adapt(&settings.speech);
        let settings = Arc::new(Mutex::new(settings));
        let audience = Arc::new(Audience::default());
        let speech = SpeechQueue::started(
            ports.server.clone(),
            ports.sound,
            audience.clone(),
            settings.clone(),
        );
        Arc::new(Self {
            store: ports.store,
            server: ports.server,
            settings,
            sessions: Mutex::default(),
            audience,
            speech,
        })
    }

    /// The events for a new view, first those that describe the present state.
    pub fn events(&self) -> Receiver<Event> {
        let sessions = self.sessions.lock().unwrap();
        self.audience
            .joined(vec![Event::Shown(sessions.shown().cloned())])
    }

    pub fn settings(&self) -> Settings {
        self.settings.lock().unwrap().clone()
    }

    /// Changes the settings, keeps them and acts on them.
    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) {
        let mut settings = self.settings.lock().unwrap();
        let before = settings.clone();
        change(&mut settings);
        if *settings == before {
            return;
        }
        if let Err(err) = self.store.keep(&settings) {
            eprintln!("riggy: {err}");
        }
        if settings.speech != before.speech {
            if !settings.speech.on {
                self.speech.clear();
            }
            self.server.adapt(&settings.speech);
        }
    }

    pub fn server_state(&self) -> ServerState {
        self.server.state()
    }

    /// The voices to choose from; none while the speech server does not answer.
    pub fn voices(&self) -> Vec<String> {
        self.server.voices()
    }

    /// Speaks a text that comes from no agent. The receiver ends when the text has been played.
    pub fn say(&self, text: &str, language: Language) -> (Answer, Receiver<()>) {
        let (waiting, played) = mpsc::channel();
        (self.speak(None, text, language, Some(waiting)), played)
    }

    fn speak(
        &self,
        agent: Option<AgentId>,
        text: &str,
        language: Language,
        waiting: Option<mpsc::Sender<()>>,
    ) -> Answer {
        let speech = self.settings.lock().unwrap().speech.clone();
        if !speech.on {
            return Answer::Silent("Speech is switched off.".into());
        }
        if let ServerState::Failed(reason) = self.server.state() {
            return Answer::Silent(format!("Riggy has no voice: {reason}."));
        }
        let words = self.store.words().remove(&language).unwrap_or_default();
        let spoken = spoken_text(text, language, &words);
        if spoken.is_empty() {
            return Answer::Silent("There is no word in the text.".into());
        }
        self.speech.add(Speech {
            spoken: Spoken {
                agent,
                text: text.into(),
            },
            utterance: Utterance {
                text: spoken,
                language,
                voice: speech.voice,
            },
            waiting,
        });
        Answer::Speaking
    }

    /// Changes the sessions and tells the views if another one is shown now, or in another state.
    fn change_sessions(&self, change: impl FnOnce(&mut Sessions)) {
        let mut sessions = self.sessions.lock().unwrap();
        let before = sessions.shown().cloned();
        change(&mut sessions);
        let now = sessions.shown().cloned();
        if now != before {
            self.audience.tell(&Event::Shown(now));
        }
    }
}

impl AgentEvents for Riggy {
    fn spoke(&self, agent: AgentId, name: &str, message: Message) -> Answer {
        self.change_sessions(|sessions| sessions.spoke(agent, name, &message));
        self.speak(Some(agent), &message.text, message.language, None)
    }

    fn left(&self, agent: AgentId) {
        self.change_sessions(|sessions| sessions.left(agent));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use riggy_domain::agent::AgentState;

    use super::*;
    use crate::fakes::{FakeServer, FakeSound, FakeStore};

    struct Scene {
        riggy: Arc<Riggy>,
        store: Arc<FakeStore>,
        server: Arc<FakeServer>,
    }

    fn scene(endless: bool) -> Scene {
        let store = Arc::new(FakeStore {
            words: [(
                Language::English,
                [("GIF".to_string(), "jiff".to_string())].into(),
            )]
            .into(),
            ..Default::default()
        });
        store.settings.lock().unwrap().speech.pause = 0.0;
        let server = Arc::new(FakeServer::default());
        let riggy = Riggy::started(Ports {
            store: store.clone(),
            server: server.clone(),
            sound: Box::new(FakeSound { endless }),
        });
        Scene {
            riggy,
            store,
            server,
        }
    }

    fn message(text: &str) -> Message {
        Message {
            text: text.into(),
            language: Language::English,
            state: AgentState::Working,
        }
    }

    /// The next event about speech.
    fn speaking(events: &Receiver<Event>) -> Option<Spoken> {
        loop {
            if let Event::Speaking(spoken) = events.recv_timeout(Duration::from_secs(5)).unwrap() {
                return spoken;
            }
        }
    }

    #[test]
    fn texts_are_written_out_and_spoken_one_after_the_other() {
        let Scene { riggy, server, .. } = scene(false);
        let events = riggy.events();
        assert_eq!(
            riggy.spoke(AgentId(1), "Codex", message("`GIF` v1.0")),
            Answer::Speaking
        );
        let (answer, played) = riggy.say("Second", Language::German);
        assert_eq!(answer, Answer::Speaking);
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
    fn switching_speech_off_silences_everything_at_once() {
        let Scene {
            riggy,
            store,
            server,
        } = scene(true);
        let events = riggy.events();
        riggy.spoke(AgentId(1), "Codex", message("First"));
        riggy.spoke(AgentId(1), "Codex", message("Second"));
        assert!(speaking(&events).is_some());
        riggy.change_settings(|settings| settings.speech.on = false);
        assert_eq!(speaking(&events), None);

        assert!(!store.settings.lock().unwrap().speech.on);
        assert_eq!(server.said.lock().unwrap().len(), 1);
        let mut third = message("Third");
        third.state = AgentState::Done;
        assert_eq!(
            riggy.spoke(AgentId(1), "Codex", third),
            Answer::Silent("Speech is switched off.".into())
        );
        assert_eq!(
            riggy.sessions.lock().unwrap().shown().unwrap().state,
            AgentState::Done
        );
    }

    #[test]
    fn an_agent_hears_why_nothing_is_spoken() {
        let Scene { riggy, server, .. } = scene(false);
        assert_eq!(
            riggy.say("🎉", Language::English).0,
            Answer::Silent("There is no word in the text.".into())
        );
        *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
        assert_eq!(
            riggy.say("Hi", Language::English).0,
            Answer::Silent("Riggy has no voice: the model is missing.".into())
        );
    }
}
