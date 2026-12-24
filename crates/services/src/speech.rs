//! The queue of everything Riggy says: one text after the other, whoever it comes from.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::messages::Event;
use riggy_domain::ports::{SoundOutput, SpeechServer};
use riggy_domain::settings::Settings;
use riggy_domain::speech::{Loudness, ServerState, Spoken, Utterance};

use crate::audience::Audience;

/// How long a text waits for a server that is still loading its model.
const PATIENCE: Duration = Duration::from_secs(60);
/// How often a waiting text looks again.
const LOOK: Duration = Duration::from_millis(20);

/// A text on its way to the loudspeakers.
pub struct Speech {
    pub spoken: Spoken,
    pub utterance: Utterance,
    /// Dropped when the text has been played, or will not be.
    pub waiting: Option<Sender<()>>,
}

pub struct SpeechQueue {
    queue: Sender<(Speech, u64)>,
    /// How often the queue was cleared; a text from before the last time is not spoken any more.
    clearings: Arc<AtomicU64>,
}

impl SpeechQueue {
    pub fn started(
        server: Arc<dyn SpeechServer>,
        sound: Box<dyn SoundOutput>,
        audience: Arc<Audience>,
        settings: Arc<Mutex<Settings>>,
    ) -> Self {
        let clearings = Arc::new(AtomicU64::new(0));
        let (heard, loudness) = mpsc::channel();
        let watchers = audience.clone();
        std::thread::spawn(move || {
            for moment in loudness {
                watchers.tell(&Event::Loudness(moment));
            }
        });
        let speaker = Speaker {
            server,
            sound,
            audience,
            settings,
            clearings: clearings.clone(),
            heard,
        };
        let (queue, speeches) = mpsc::channel();
        std::thread::spawn(move || speaker.run(speeches));
        Self { queue, clearings }
    }

    pub fn add(&self, speech: Speech) {
        let _ = self
            .queue
            .send((speech, self.clearings.load(Ordering::SeqCst)));
    }

    /// Ends the present text at once and forgets the waiting ones.
    pub fn clear(&self) {
        self.clearings.fetch_add(1, Ordering::SeqCst);
    }
}

/// The thread behind the queue.
struct Speaker {
    server: Arc<dyn SpeechServer>,
    sound: Box<dyn SoundOutput>,
    audience: Arc<Audience>,
    settings: Arc<Mutex<Settings>>,
    clearings: Arc<AtomicU64>,
    heard: Sender<Loudness>,
}

impl Speaker {
    fn run(&self, speeches: Receiver<(Speech, u64)>) {
        let mut next = Instant::now();
        for (speech, clearing) in speeches {
            let wanted = || self.clearings.load(Ordering::SeqCst) == clearing;
            if !wait_until(|| Instant::now() >= next, &wanted) {
                continue;
            }
            if let Err(err) = self.speak(&speech, &wanted) {
                eprintln!("riggy: a text was not spoken: {err}");
            }
            drop(speech.waiting);
            let pause = self.settings.lock().unwrap().speech.pause;
            next = Instant::now() + Duration::from_secs_f32(pause.clamp(0.0, 60.0));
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

        let tempo = self.settings.lock().unwrap().speech.tempo;
        let mut playback = self.sound.playback(tempo, self.heard.clone())?;
        self.audience
            .tell(&Event::Speaking(Some(speech.spoken.clone())));
        let result = self.server.speech(&speech.utterance, &mut |samples| {
            playback.push(samples);
            wanted()
        });
        playback.finish();
        wait_until(|| playback.played(), wanted);
        self.audience.tell(&Event::Speaking(None));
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
