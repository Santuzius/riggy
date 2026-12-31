//! The queue of everything Riggy says: one text after the other, whoever it comes from.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::agent::AgentId;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::Event;
use riggy_domain::ports::{OtherSounds, SoundOutput, SpeechServer};
use riggy_domain::settings::Settings;
use riggy_domain::speech::{ServerState, Spoken, Utterance};

use crate::audience::Audience;

/// How long a text waits for a server that is still loading its model.
const PATIENCE: Duration = Duration::from_secs(60);
/// How often a waiting text looks again.
const LOOK: Duration = Duration::from_millis(20);

/// The voice to use, and whose sleep can stop this text.
#[derive(Clone, Copy)]
pub enum Voice<'a> {
    Default,
    Sample(AgentProgram),
    Named(AgentProgram),
    Agent(AgentId, &'a str),
}

impl<'a> Voice<'a> {
    pub fn program(self) -> Option<&'a str> {
        match self {
            Self::Default => None,
            Self::Sample(agent) | Self::Named(agent) => Some(agent.name()),
            Self::Agent(_, name) => Some(name),
        }
    }

    pub fn owner(self) -> Option<AgentProgram> {
        match self {
            Self::Default | Self::Sample(_) => None,
            Self::Named(agent) => Some(agent),
            Self::Agent(_, name) => Some(AgentProgram::for_name(name)),
        }
    }

    pub fn id(self) -> Option<AgentId> {
        match self {
            Self::Agent(id, _) => Some(id),
            _ => None,
        }
    }
}

/// A text on its way to the loudspeakers.
pub struct Speech {
    /// Kept with the text even if its agent disconnects before it is heard.
    pub program: Option<String>,
    /// Which Riggy can be put to sleep to stop this text.
    pub owner: Option<AgentProgram>,
    pub spoken: Spoken,
    pub utterance: Utterance,
    /// Dropped when the text has been played, or will not be.
    pub waiting: Option<Sender<()>>,
}

pub struct SpeechQueue {
    queue: Sender<(Speech, u64)>,
    wanted: Arc<Mutex<Wanted>>,
}

/// The texts that are spoken or wait for it. One that is not here any more ends at once, or is left out.
#[derive(Default)]
struct Wanted {
    texts: Vec<(u64, Spoken, Option<AgentProgram>)>,
    /// How many there have ever been, which numbers them.
    count: u64,
}

impl Wanted {
    fn add(&mut self, text: Spoken, owner: Option<AgentProgram>) -> u64 {
        self.count += 1;
        self.texts.push((self.count, text, owner));
        self.count
    }

    fn remove(&mut self, number: u64) {
        self.texts.retain(|(known, ..)| *known != number);
    }

    fn has(&self, number: u64) -> bool {
        self.texts.iter().any(|(known, ..)| *known == number)
    }
}

impl SpeechQueue {
    pub fn started(
        server: Arc<dyn SpeechServer>,
        sound: Box<dyn SoundOutput>,
        others: Box<dyn OtherSounds>,
        audience: Arc<Audience>,
        settings: Arc<Mutex<Settings>>,
    ) -> Self {
        let wanted = Arc::new(Mutex::default());
        let speaker = Speaker {
            server,
            sound,
            others,
            audience,
            settings,
            wanted: wanted.clone(),
        };
        let (queue, speeches) = mpsc::channel();
        std::thread::spawn(move || speaker.run(speeches));
        Self { queue, wanted }
    }

    pub fn add(&self, speech: Speech) {
        let number = self
            .wanted
            .lock()
            .unwrap()
            .add(speech.spoken.clone(), speech.owner);
        let _ = self.queue.send((speech, number));
    }

    /// Ends the present text at once and forgets the waiting ones.
    pub fn clear(&self) {
        self.wanted.lock().unwrap().texts.clear();
    }

    /// Ends the speech owned by this Riggy.
    pub fn silence(&self, agent: AgentProgram) {
        self.wanted
            .lock()
            .unwrap()
            .texts
            .retain(|(_, _, owner)| *owner != Some(agent));
    }

    /// Whether nothing is spoken or waits for it.
    pub fn is_silent(&self) -> bool {
        self.wanted.lock().unwrap().texts.is_empty()
    }

    /// Ends this text at once, or leaves it out if it still waits. The others are spoken.
    pub fn drop(&self, text: &Spoken) {
        let mut wanted = self.wanted.lock().unwrap();
        wanted.texts.retain(|(_, waiting, _)| waiting != text);
    }
}

/// The thread behind the queue.
struct Speaker {
    server: Arc<dyn SpeechServer>,
    sound: Box<dyn SoundOutput>,
    others: Box<dyn OtherSounds>,
    audience: Arc<Audience>,
    settings: Arc<Mutex<Settings>>,
    wanted: Arc<Mutex<Wanted>>,
}

impl Speaker {
    fn run(&self, speeches: Receiver<(Speech, u64)>) {
        let mut next = Instant::now();
        for (speech, number) in speeches {
            let wanted = || self.wanted.lock().unwrap().has(number);
            if !wait_until(|| Instant::now() >= next, &wanted) {
                self.leave_others_alone();
                continue;
            }
            if let Err(err) = self.speak(&speech, &wanted) {
                eprintln!("riggy: a text was not spoken: {err}");
            }
            self.wanted.lock().unwrap().remove(number);
            self.leave_others_alone();
            drop(speech.waiting);
            let pause = self.settings.lock().unwrap().speech.pause;
            next = Instant::now() + Duration::from_secs_f32(pause.clamp(0.0, 60.0));
        }
    }

    /// Other programs are as loud as before again, unless the next text already waits: they would only be so for the pause before it.
    fn leave_others_alone(&self) {
        if self.wanted.lock().unwrap().texts.is_empty() {
            self.others.dim(None);
        }
    }

    fn speak(&self, speech: &Speech, wanted: &dyn Fn() -> bool) -> Result<(), String> {
        let deadline = Instant::now() + PATIENCE;
        let loading = || self.server.state() == ServerState::Starting && Instant::now() < deadline;
        if !wait_until(|| !loading(), wanted) {
            return Ok(());
        }
        match self.server.state() {
            ServerState::Ready => {}
            ServerState::Starting => return Err("the speech server takes too long to start".into()),
            ServerState::Off => return Ok(()),
            ServerState::Failed(reason) => return Err(reason),
        }

        let (delivery, dimming) = {
            let settings = self.settings.lock().unwrap();
            let agent = speech.program.as_deref().and_then(AgentProgram::named);
            (settings.voice(agent).delivery(), settings.speech.dimming())
        };
        // A stream belongs to one text. Drain its last measurements before announcing silence, even if it was cut short.
        let (heard, loudness) = mpsc::channel();
        let mut playback = self.sound.playback(delivery, heard)?;
        let program = speech.program.clone();
        self.others.dim(dimming);
        self.audience.tell(&Event::Speaking {
            already_playing: false,
            program: program.clone(),
            spoken: Some(speech.spoken.clone()),
        });
        let result = std::thread::scope(|scope| {
            let program = &program;
            scope.spawn(move || {
                for moment in loudness {
                    self.audience.tell(&Event::Loudness {
                        program: program.clone(),
                        moment,
                    });
                }
            });
            let result = self.server.speech(&speech.utterance, &mut |samples| {
                playback.push(samples);
                wanted()
            });
            playback.finish();
            wait_until(|| playback.played(), wanted);
            drop(playback);
            result
        });
        self.audience.tell(&Event::Speaking {
            already_playing: false,
            program,
            spoken: None,
        });
        result
    }
}

/// Waits until `reached` holds and returns true, or false as soon as nobody wants it any more.
fn wait_until(reached: impl Fn() -> bool, wanted: &dyn Fn() -> bool) -> bool {
    loop {
        if !wanted() {
            return false;
        }
        if reached() {
            return true;
        }
        std::thread::sleep(LOOK);
    }
}
