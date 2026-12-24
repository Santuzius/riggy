//! The speech server: [qwentts.cpp](https://github.com/ServeurpersoCom/qwentts.cpp) with Qwen3-TTS. Riggy runs one of its own, or uses one that already runs at an address the user gives.

use std::fs::File;
use std::io::Read;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::language::Language;
use riggy_domain::ports::{SAMPLE_RATE, SpeechServer};
use riggy_domain::settings::SpeechSettings;
use riggy_domain::speech::{ServerState, Utterance};
use serde_json::{Value, json};

use crate::child::{bound_child, own_program};

const PROGRAM: &str = "tts-server";
const TALKER: &str = "qwen-talker-0.6b-customvoice-Q8_0.gguf";
const CODEC: &str = "qwen-tokenizer-12hz-Q8_0.gguf";
/// How often a running server is looked at.
const WATCH: Duration = Duration::from_secs(5);
/// How often one that is starting is looked at.
const START_WATCH: Duration = Duration::from_millis(250);
/// How long loading the model may take.
const START_LIMIT: Duration = Duration::from_secs(90);
/// A server that ended is started again at most this often.
const RESTART_PAUSE: Duration = Duration::from_secs(30);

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
    /// `models` is the folder with the voice model, `log` the file for what Riggy's own server reports.
    pub fn new(models: PathBuf, log: PathBuf) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(ServerState::Off),
            address: Mutex::default(),
            voices: Mutex::default(),
        });
        let (wishes, wished) = mpsc::channel();
        let watch = Watch {
            shared: shared.clone(),
            models,
            log,
            child: None,
            started: None,
        };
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

/// The thread that starts, watches and ends the server.
struct Watch {
    shared: Arc<Shared>,
    models: PathBuf,
    log: PathBuf,
    child: Option<Child>,
    /// When the child was started last.
    started: Option<Instant>,
}

impl Watch {
    fn run(mut self, wishes: Receiver<SpeechSettings>) {
        let mut wish: Option<SpeechSettings> = None;
        loop {
            let pause = match self.state() {
                ServerState::Starting => START_WATCH,
                ServerState::Off => Duration::MAX,
                _ => WATCH,
            };
            match wishes.recv_timeout(pause) {
                Ok(settings) => {
                    // Voice and tempo belong to each text; only these two concern the server itself.
                    let changed = wish
                        .as_ref()
                        .is_none_or(|w| w.on != settings.on || w.server != settings.server);
                    if changed {
                        self.end_child();
                        self.started = None;
                        self.shared.voices.lock().unwrap().clear();
                        self.set(if settings.on {
                            ServerState::Starting
                        } else {
                            ServerState::Off
                        });
                    }
                    wish = Some(settings);
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.end_child(),
            }
            if let Some(settings) = wish.as_ref().filter(|settings| settings.on) {
                let address = settings.server.trim_end_matches('/').to_owned();
                let state = if address.is_empty() {
                    self.own_server()
                } else {
                    self.server_at(address)
                };
                self.set(state);
            }
        }
    }

    fn state(&self) -> ServerState {
        self.shared.state.lock().unwrap().clone()
    }

    fn set(&self, state: ServerState) {
        let mut present = self.shared.state.lock().unwrap();
        if let (ServerState::Failed(reason), true) = (&state, *present != state) {
            eprintln!("riggy: speech server: {reason}");
        }
        *present = state;
    }

    /// The state of a server that others run.
    fn server_at(&self, address: String) -> ServerState {
        if !answers(&address) {
            return ServerState::Failed(format!("no speech server answers at {address}"));
        }
        *self.shared.address.lock().unwrap() = address;
        self.welcome();
        ServerState::Ready
    }

    /// Starts Riggy's own server if it does not run, and tells its state.
    fn own_server(&mut self) -> ServerState {
        let ended = match &mut self.child {
            Some(child) => match child.try_wait() {
                Ok(None) => None,
                Ok(Some(status)) => Some(format!("it ended with {status}")),
                Err(err) => Some(err.to_string()),
            },
            None => Some(String::new()),
        };
        if let Some(reason) = ended {
            self.child = None;
            if self
                .started
                .is_some_and(|started| started.elapsed() < RESTART_PAUSE)
            {
                return if reason.is_empty() {
                    self.state()
                } else {
                    ServerState::Failed(reason)
                };
            }
            self.started = Some(Instant::now());
            return match self.started_child() {
                Ok(child) => {
                    self.child = Some(child);
                    ServerState::Starting
                }
                Err(reason) => ServerState::Failed(reason),
            };
        }
        if self.state() == ServerState::Ready {
            return ServerState::Ready;
        }
        let address = self.shared.address.lock().unwrap().clone();
        if answers(&address) {
            // The first sentence after an update takes seconds, because the graphics driver prepares its programs then. This one nobody hears.
            let silent = Utterance {
                text: "Hello.".into(),
                language: Language::English,
                voice: String::new(),
            };
            let _ = speech(&address, &silent, &mut |_| true);
            self.welcome();
            return ServerState::Ready;
        }
        if self
            .started
            .is_some_and(|started| started.elapsed() > START_LIMIT)
        {
            self.end_child();
            return ServerState::Failed("it did not answer in time".into());
        }
        ServerState::Starting
    }

    fn started_child(&self) -> Result<Child, String> {
        let [talker, codec] = [TALKER, CODEC].map(|name| self.models.join(name));
        if !talker.exists() || !codec.exists() {
            return Err(format!(
                "the voice model is missing in {}",
                self.models.display()
            ));
        }
        let port = free_port().map_err(|err| format!("no free port: {err}"))?;
        let mut command = Command::new(own_program(PROGRAM));
        command
            .arg("--model")
            .arg(&talker)
            .arg("--codec")
            .arg(&codec);
        command.args([
            "--device",
            "Vulkan0",
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
        ]);
        command.stdin(Stdio::null()).stdout(Stdio::null());
        // It writes some lines for every sentence; each start begins a new log.
        let folder = self.log.parent().map(std::fs::create_dir_all);
        if let (Some(Ok(())), Ok(log)) = (folder, File::create(&self.log)) {
            command.stderr(log);
        }
        if let Some(driver) = strongest_card_driver() {
            command.env("VK_DRIVER_FILES", driver);
        }
        if TALKER.contains("Q4") {
            // Without it the model does not find the end of a sentence on some cards.
            command.env("GGML_VK_DISABLE_INTEGER_DOT_PRODUCT", "1");
        }
        let child =
            bound_child(&mut command).map_err(|err| format!("cannot start {PROGRAM}: {err}"))?;
        *self.shared.address.lock().unwrap() = format!("http://127.0.0.1:{port}");
        Ok(child)
    }

    /// Asks a server that has come up for its voices.
    fn welcome(&self) {
        let mut voices = self.shared.voices.lock().unwrap();
        if voices.is_empty() {
            *voices = server_voices(&self.shared.address.lock().unwrap());
        }
    }

    fn end_child(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A port nobody uses. Another program could take it before the server does, which then ends and gets a new one.
fn free_port() -> std::io::Result<u16> {
    Ok(TcpListener::bind("127.0.0.1:0")?.local_addr()?.port())
}

/// The Vulkan driver of the strongest graphics card, where there are several: the server takes the first card it is offered, which is often the weak one. None leaves the choice to the system.
fn strongest_card_driver() -> Option<PathBuf> {
    const FOLDERS: [&str; 3] = [
        "/run/opengl-driver/share/vulkan/icd.d",
        "/etc/vulkan/icd.d",
        "/usr/share/vulkan/icd.d",
    ];
    if std::env::var_os("VK_DRIVER_FILES").is_some() {
        return None;
    }
    let cards = std::fs::read_dir("/sys/class/drm").ok()?;
    let makers: Vec<String> = cards
        .flatten()
        .filter_map(|card| std::fs::read_to_string(card.path().join("device/vendor")).ok())
        .map(|maker| maker.trim().to_owned())
        .collect();
    // The numbers of NVIDIA and AMD on the PCI bus.
    let (maker, driver) = [("0x10de", "nvidia_icd"), ("0x1002", "radeon_icd")]
        .into_iter()
        .find(|(number, _)| makers.iter().any(|maker| maker == number))?;
    if makers.iter().all(|other| other == maker) {
        return None;
    }
    let files = FOLDERS
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .flatten();
    files.map(|file| file.path()).find(|file| {
        file.file_name()
            .is_some_and(|name| name.to_string_lossy().starts_with(driver))
    })
}

fn agent(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .build()
        .into()
}

fn answers(address: &str) -> bool {
    agent(Duration::from_secs(1))
        .get(format!("{address}/health"))
        .call()
        .is_ok()
}

fn server_voices(address: &str) -> Vec<String> {
    let answer = agent(Duration::from_secs(2))
        .get(format!("{address}/v1/audio/voices"))
        .call();
    let body = answer
        .ok()
        .and_then(|mut answer| answer.body_mut().read_json::<Value>().ok())
        .unwrap_or_default();
    // Either {"voices": [{"name": …}]} or a plain list, with names or objects.
    let list = body
        .get("voices")
        .unwrap_or(&body)
        .as_array()
        .cloned()
        .unwrap_or_default();
    list.iter()
        .filter_map(|voice| voice.as_str().or(voice["name"].as_str()))
        .map(str::to_owned)
        .collect()
}

fn speech(
    address: &str,
    utterance: &Utterance,
    samples: &mut dyn FnMut(&[f32]) -> bool,
) -> Result<(), String> {
    let mut body = json!({
        "input": utterance.text,
        "language": utterance.language.name(),
        "instructions": "Speak in a calm, neutral, matter-of-fact tone. Do not laugh.",
        "temperature": 0.6,
        "subtalker_temperature": 0.6,
        "seed": 2,
        "response_format": "pcm",
    });
    if !utterance.voice.is_empty() {
        body["voice"] = utterance.voice.as_str().into();
    }
    let answer = agent(Duration::from_secs(300))
        .post(format!("{address}/v1/audio/speech"))
        .send_json(body)
        .map_err(|err| format!("the speech server at {address} refused it: {err}"))?;
    let mut sound = answer.into_body().into_reader();
    // 16-bit samples; a piece may end in the middle of one.
    let mut buffer = vec![0u8; SAMPLE_RATE as usize / 5];
    let mut held = 0;
    loop {
        let read = sound
            .read(&mut buffer[held..])
            .map_err(|err| format!("the speech server stopped: {err}"))?;
        if read == 0 {
            return Ok(());
        }
        let filled = held + read;
        let (pairs, rest) = buffer[..filled].as_chunks::<2>();
        let piece: Vec<f32> = pairs
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.0)
            .collect();
        held = rest.len();
        if !samples(&piece) {
            return Ok(());
        }
        buffer.copy_within(filled - held..filled, 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake_server::{FakeServer, waited_for};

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
