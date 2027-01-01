//! The speech server: [qwentts.cpp](https://github.com/ServeurpersoCom/qwentts.cpp) with Qwen3-TTS. Riggy runs one of its own, or uses one that already runs at an address the user gives.

mod client;
mod download;
#[cfg(test)]
mod fake;
mod model;
mod watch;

use std::path::PathBuf;
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use riggy_domain::ports::SpeechServer;
use riggy_domain::settings::SpeechSettings;
use riggy_domain::speech::{ServerState, Utterance};

use self::client::speech;
pub use self::download::QwenDownload;
use self::watch::Watch;

pub struct QwenServer {
    shared: Arc<Shared>,
    wishes: Sender<SpeechSettings>,
}

/// What the watching thread finds out.
struct Shared {
    state: Mutex<ServerState>,
    address: Mutex<String>,
    voices: Mutex<Vec<String>>,
}

impl QwenServer {
    /// `models` is Riggy's own folder for the voice model, `log` the file for what Riggy's own server reports.
    pub fn new(models: PathBuf, log: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(ServerState::Off),
            address: Mutex::default(),
            voices: Mutex::default(),
        });
        let (wishes, wished) = mpsc::channel();
        let watch = Watch::new(shared.clone(), models, log);
        // The child is bound to this thread, which lives as long as Riggy.
        std::thread::spawn(move || watch.run(wished));
        Self { shared, wishes }
    }
}

impl SpeechServer for QwenServer {
    fn adapt(&self, settings: &SpeechSettings) {
        // Set here already, so that nobody finds the old state before the thread has woken up.
        let state = if settings.on {
            ServerState::Starting
        } else {
            ServerState::Off
        };
        let ready = settings.on && *self.shared.state.lock().unwrap() == ServerState::Ready;
        if !ready {
            *self.shared.state.lock().unwrap() = state;
        }
        let _ = self.wishes.send(settings.clone());
    }

    fn state(&self) -> ServerState {
        self.shared.state.lock().unwrap().clone()
    }

    fn voices(&self) -> Vec<String> {
        self.shared.voices.lock().unwrap().clone()
    }

    fn speech(
        &self,
        utterance: &Utterance,
        samples: &mut dyn FnMut(&[f32]) -> bool,
    ) -> Result<(), String> {
        let address = self.shared.address.lock().unwrap().clone();
        speech(&address, utterance, samples)
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::language::Language;

    use super::*;
    use crate::speech_server::fake::{FakeServer, waited_for};

    #[test]
    fn a_running_server_is_used_and_its_loss_noticed() {
        let fake = FakeServer::started();
        let server = QwenServer::new("/nonexistent".into(), "/nonexistent".into());
        assert_eq!(server.state(), ServerState::Off);
        server.adapt(&SpeechSettings {
            server: fake.address(),
            ..Default::default()
        });
        assert_eq!(
            waited_for(|| server.state(), ServerState::Starting),
            ServerState::Ready
        );
        assert_eq!(server.voices(), ["serena", "ryan"]);

        let mut heard = Vec::new();
        let utterance = Utterance {
            text: "Guten Tag.".into(),
            language: Language::German,
            voice: "ryan".into(),
        };
        let mut keep = |samples: &[f32]| {
            heard.extend_from_slice(samples);
            true
        };
        server.speech(&utterance, &mut keep).unwrap();
        assert_eq!(heard.len(), FakeServer::SAMPLES);
        assert!(heard.iter().all(|sample| *sample == 0.25));
        let asked = &fake.asked()[0];
        assert_eq!(
            (&asked["input"], &asked["voice"], &asked["language"]),
            (&"Guten Tag.".into(), &"ryan".into(), &"German".into())
        );

        heard.clear();
        let utterance = Utterance {
            text: FakeServer::SKIPPED.into(),
            ..utterance
        };
        let mut keep = |samples: &[f32]| {
            heard.extend_from_slice(samples);
            true
        };
        server.speech(&utterance, &mut keep).unwrap();
        assert_eq!(heard.last(), Some(&0.25));
        assert_eq!(fake.asked().len(), 3);

        server.adapt(&SpeechSettings {
            on: false,
            ..Default::default()
        });
        assert_eq!(server.state(), ServerState::Off);
    }

    #[test]
    fn a_missing_model_is_named() {
        let server = QwenServer::new("/nonexistent".into(), "/nonexistent".into());
        server.adapt(&SpeechSettings::default());
        let state = waited_for(|| server.state(), ServerState::Starting);
        assert_eq!(
            state,
            ServerState::Failed("the voice model is missing in /nonexistent".into())
        );
    }
}
