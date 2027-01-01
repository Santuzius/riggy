//! What is spoken, shown or repeated, and why not.

use std::fmt;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use riggy_domain::agent::{AgentSession, AgentState};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::language::Language;
use riggy_domain::messages::Answer;
use riggy_domain::speech::{ServerState, Spoken, Utterance};

use super::Riggy;
use crate::presence::Presence;
use crate::pronunciation::{spoken_text, with_defaults};
use crate::sessions::{Last, Sessions};
use crate::speech::{Speech, Voice};

/// How long a view may take to start. Until then it still shows what came before.
pub(super) const VIEW_START: Duration = Duration::from_secs(20);

impl Riggy {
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
        self.say_with(Voice::Default, text, language)
    }

    pub fn say_as(
        &self,
        agent: AgentProgram,
        text: &str,
        language: Language,
    ) -> Result<Receiver<()>, Silence> {
        self.appear(agent);
        self.say_with(Voice::Named(agent), text, language)
    }

    fn say_with(
        &self,
        voice: Voice<'_>,
        text: &str,
        language: Language,
    ) -> Result<Receiver<()>, Silence> {
        let (waiting, played) = mpsc::channel();
        self.speak(voice, text, language, Some(waiting))?;
        Ok(played)
    }

    /// Plays a sample of the selected agent's voice from the settings.
    pub fn listen(
        &self,
        agent: AgentProgram,
        text: &str,
        language: Language,
    ) -> Result<(), Silence> {
        self.speak(Voice::Sample(agent), text, language, None)
    }

    /// Whether the agent of this Riggy has said something that [`Riggy::repeat`] can say now.
    pub fn can_repeat(&self, program: AgentProgram) -> bool {
        !self.is_asleep(program) && self.sessions.lock().unwrap().last(Some(program)).is_some()
    }

    /// Says again what an agent has said last, the one of this Riggy or any, and shows its state again. The receiver ends when the text has been played, or at once if the user can only read it.
    pub fn repeat(&self, program: Option<AgentProgram>) -> Result<Receiver<()>, Silence> {
        {
            let sleep = self.sleep.lock().unwrap();
            let sessions = self.sessions.lock().unwrap();
            let asked = program.map_or_else(|| sessions.existing(), |program| vec![program]);
            if sleep.all_asleep(&asked) {
                return Err(Silence::Asleep);
            }
        }
        let mut last = None;
        self.change_sessions(|sessions| last = sessions.repeat(program));
        let Last { session, language } = last.ok_or(Silence::NothingYet)?;
        let (waiting, played) = mpsc::channel();
        match self.speak(
            Voice::Agent(session.id, &session.name),
            &session.text,
            language,
            Some(waiting),
        ) {
            Err(silence) if !self.can_be_read(&session) => Err(silence),
            _ => Ok(played),
        }
    }

    /// Speaks what an agent says, and tells whether the user gets it, in whatever way.
    pub(super) fn deliver(&self, session: &AgentSession, language: Language) -> Answer {
        let voice = Voice::Agent(session.id, &session.name);
        let silence = match self.speak(voice, &session.text, language, None) {
            Ok(()) => return Answer::Delivered,
            Err(silence) => silence,
        };
        if self.can_be_read(session) {
            return Answer::Delivered;
        }
        Answer::NotDelivered(match silence {
            Silence::NoWord => Some(silence.to_string()),
            // That is up to the user.
            Silence::Asleep | Silence::Off | Silence::NoVoice(_) | Silence::NothingYet => None,
        })
    }

    /// Whether this message is visible now or will be when the requested view opens.
    fn can_be_read(&self, session: &AgentSession) -> bool {
        let settings = self.settings.lock().unwrap();
        let sleep = self.sleep.lock().unwrap();
        let sessions = self.sessions.lock().unwrap();
        let presence = Presence::of(&settings, &sleep, &sessions);
        let asked = *self.view_asked.lock().unwrap();
        (self.is_in_sight(presence.card) || asked.is_some_and(|since| since.elapsed() < VIEW_START))
            && presence
                .in_effect(&settings)
                .show_texts(&self.server.state())
            && presence.shows(session)
    }

    fn speak(
        &self,
        voice: Voice<'_>,
        text: &str,
        language: Language,
        waiting: Option<mpsc::Sender<()>>,
    ) -> Result<(), Silence> {
        // Keep these locked through queueing so a concurrent click cannot miss this text.
        let settings = self.settings.lock().unwrap();
        let sleep = self.sleep.lock().unwrap();
        let asleep = match voice.owner() {
            Some(program) => sleep.is_asleep(program),
            None => sleep.all_asleep(&self.sessions.lock().unwrap().existing()),
        };
        if asleep {
            return Err(Silence::Asleep);
        }
        let speech = &settings.speech;
        if !speech.on {
            return Err(Silence::Off);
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
            program: voice.program().map(str::to_owned),
            owner: voice.owner(),
            spoken: Spoken {
                agent: voice.id(),
                text: text.into(),
            },
            utterance: Utterance {
                text: spoken,
                language,
                voice: settings
                    .voice(voice.program().and_then(AgentProgram::named))
                    .name
                    .clone(),
            },
            waiting,
        });
        Ok(())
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
            Self::NothingYet => f.write_str("Nothing has been said since Riggy was started."),
        }
    }
}
