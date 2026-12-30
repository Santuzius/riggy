//! The thread that starts, watches and ends the server.

use std::fs::File;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use riggy_domain::language::Language;
use riggy_domain::settings::{GraphicsCard, SpeechSettings, VoiceModel};
use riggy_domain::speech::{ServerState, Utterance};

use super::Shared;
use super::client::{answers, server_voices, speech};
use super::model::{model_files, model_folder};
use crate::processes::child::{bound_child, own_program};
use crate::processes::graphics::driver;

const PROGRAM: &str = "tts-server";
/// How often a running server is looked at.
const WATCH: Duration = Duration::from_secs(5);
/// How often to look whether something that was missing has come.
const MISSING_WATCH: Duration = Duration::from_secs(1);
/// How often one that is starting is looked at.
const START_WATCH: Duration = Duration::from_millis(250);
/// How long loading the model may take.
const START_LIMIT: Duration = Duration::from_secs(90);
/// A server that ended is started again at most this often.
const RESTART_PAUSE: Duration = Duration::from_secs(30);

pub(super) struct Watch {
    shared: Arc<Shared>,
    models: PathBuf,
    log: PathBuf,
    child: Option<Child>,
    /// When the child was started last.
    started: Option<Instant>,
}

impl Watch {
    pub(super) fn new(shared: Arc<Shared>, models: PathBuf, log: PathBuf) -> Self {
        Self {
            shared,
            models,
            log,
            child: None,
            started: None,
        }
    }

    pub(super) fn run(mut self, wishes: Receiver<SpeechSettings>) {
        let mut wish: Option<SpeechSettings> = None;
        loop {
            let pause = match self.state() {
                ServerState::Starting => START_WATCH,
                ServerState::Off => Duration::MAX,
                ServerState::Failed(_) if self.started.is_none() => MISSING_WATCH,
                _ => WATCH,
            };
            match wishes.recv_timeout(pause) {
                Ok(settings) => {
                    // Voice, tempo and effect belong to each text; only the rest concerns the server itself.
                    let changed = wish.as_ref().is_none_or(|w| {
                        (w.on, &w.server, w.model, &w.model_folder)
                            != (
                                settings.on,
                                &settings.server,
                                settings.model,
                                &settings.model_folder,
                            )
                    });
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
                    self.own_server(settings)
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
    fn own_server(&mut self, settings: &SpeechSettings) -> ServerState {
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
            let folder = model_folder(settings, &self.models);
            let files = model_files(settings.model).map(|file| folder.join(file.name));
            if !files.iter().all(|file| file.exists()) {
                // It starts as soon as they are there.
                self.started = None;
                return ServerState::Failed(format!(
                    "the voice model is missing in {}",
                    folder.display()
                ));
            }
            self.started = Some(Instant::now());
            return match self.started_child(settings.model, &files) {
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

    fn started_child(
        &self,
        model: VoiceModel,
        [talker, codec]: &[impl AsRef<Path>; 2],
    ) -> Result<Child, String> {
        let port = free_port().map_err(|err| format!("no free port: {err}"))?;
        let mut command = Command::new(own_program(PROGRAM));
        command
            .arg("--model")
            .arg(talker.as_ref())
            .arg("--codec")
            .arg(codec.as_ref());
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
        if let Some(driver) = driver(GraphicsCard::Strongest) {
            command.env("VK_DRIVER_FILES", driver);
        }
        if model == VoiceModel::Small {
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
