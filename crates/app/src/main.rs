//! The program `riggy`: chooses the adapters and starts the core or the MCP server of an agent.

use std::ffi::OsStr;
use std::io::BufReader;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use riggy_domain::agent::AgentState;
use riggy_domain::language::Language;
use riggy_domain::messages::{Client, Servers};
use riggy_domain::ports::{AgentBrowser, CoreLink, SettingsStore};
use riggy_domain::settings::Settings;
use riggy_inbound::command_line::{self, Invocation, Server, USAGE};
use riggy_inbound::mcp;
use riggy_inbound::mcp::browsing::{self, Browsing, Programs};
use riggy_inbound::mcp::speaking::{self, Speaking};
use riggy_inbound::{socket, tray};
use riggy_infrastructure::agent_browser::RenderersBrowser;
use riggy_infrastructure::core_socket::{self, CoreSocket};
use riggy_infrastructure::desktop::autostart::AutostartEntry;
use riggy_infrastructure::desktop::{FreeDesktop, old_kwin_script};
use riggy_infrastructure::files::settings::SettingsFiles;
use riggy_infrastructure::files::{folders, rooms};
use riggy_infrastructure::processes::child;
use riggy_infrastructure::processes::signals::EndSignals;
use riggy_infrastructure::processes::tools::PipedProgram;
use riggy_infrastructure::processes::view::GodotView;
use riggy_infrastructure::sound::Loudspeakers;
use riggy_infrastructure::sound::others::{self, PipeWireStreams};
use riggy_infrastructure::speech_server::{QwenDownload, QwenServer};
use riggy_services::{Ports, Riggy};

/// How long a core that was just started may take until it listens.
const CORE_START: Duration = Duration::from_secs(5);

/// How often to look whether the user has edited the settings.
const SETTINGS_WATCH: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    let result = match command_line::invocation(std::env::args()) {
        Ok(Invocation::Core { asleep }) => core(asleep),
        Ok(Invocation::Settings) => settings(),
        Ok(Invocation::Browse(url)) => RenderersBrowser
            .show(&present_settings().browser, url.as_deref())
            .map_err(Into::into),
        Ok(Invocation::Dim) => {
            others::dim_until_the_input_ends(BufReader::new(std::io::stdin())).map_err(Into::into)
        }
        Ok(Invocation::Mcp(server)) => mcp_server(server),
        Ok(Invocation::Say { text, language }) => say(text, language),
        Ok(Invocation::Repeat) => repeat(),
        Ok(Invocation::Show(state)) => show(state),
        Ok(Invocation::McpHelp(server)) => {
            let help = match server {
                Server::Speaking => speaking::help(&present_settings()),
                Server::Browsing => browsing::help(),
            };
            print!("{help}");
            Ok(())
        }
        Ok(Invocation::Help) => {
            println!("{USAGE}");
            Ok(())
        }
        Err(message) => {
            eprintln!("riggy: {message}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("riggy: {err}");
            ExitCode::FAILURE
        }
    }
}

type Outcome = Result<(), Box<dyn std::error::Error>>;

fn settings_files() -> SettingsFiles {
    SettingsFiles::new(folders::config().join("riggy"))
}

fn core(asleep: bool) -> Outcome {
    let path = folders::socket();
    let fault = |err| format!("cannot listen on {}: {err}", path.display());
    let Some(_lock) = socket::only_core(&path).map_err(fault)? else {
        println!("Riggy already runs.");
        return Ok(());
    };
    let listener = socket::listener(&path).map_err(fault)?;
    // Before the view opens its window.
    old_kwin_script::remove(&folders::config(), &folders::data());
    let models = folders::data().join("qwentts/models");
    let app_image = std::env::var_os("APPIMAGE");
    let riggy = Riggy::started(
        Ports {
            store: Arc::new(settings_files()),
            server: Arc::new(QwenServer::new(
                models.clone(),
                folders::state().join("speech-server.log"),
            )),
            sound: Box::new(Loudspeakers),
            others: Box::new(PipeWireStreams::new()),
            view: Box::new(GodotView::new(
                std::env::var_os("RIGGY_VIEW")
                    .map_or_else(|| child::own_program("riggy-view"), Into::into),
                rooms::own_room(),
            )),
            autostart: Box::new(AutostartEntry::new(
                folders::config().join("autostart"),
                app_image.clone().map(Into::into),
            )),
            download: Box::new(QwenDownload::new(models)),
            browser: Box::new(RenderersBrowser),
            servers: servers(app_image.as_deref()),
        },
        asleep,
    );
    let in_tray = riggy.clone();
    std::thread::spawn(move || tray::run(&in_tray, &FreeDesktop::new()));
    let watching = riggy.clone();
    std::thread::spawn(move || {
        watching.look_for_browsers();
        loop {
            for _ in 0..4 {
                std::thread::sleep(SETTINGS_WATCH / 4);
                watching.look_around();
                watching.calm_down();
                watching.take_leave();
            }
            watching.read_settings();
        }
    });
    socket::serve(&listener, &riggy);
    Ok(())
}

/// How agents start the MCP servers, from the AppImage if Riggy runs from one.
fn servers(app_image: Option<&OsStr>) -> Servers {
    let command = |words: &[&str]| words.iter().map(|&word| word.into()).collect();
    match app_image.map(OsStr::to_string_lossy) {
        Some(file) => Servers {
            speaking: command(&[&file, "mcp"]),
            browsing: command(&[&file, "mcp", "browser"]),
        },
        None => Servers {
            speaking: command(&["riggy", "mcp"]),
            browsing: command(&["riggy", "mcp", "browser"]),
        },
    }
}

/// The settings for a client, which leaves complaints about the file to the core.
fn present_settings() -> Settings {
    settings_files().settings().unwrap_or_default()
}

fn mcp_server(server: Server) -> Outcome {
    // Only now and never later: a Riggy that the user quits stays quit.
    let core_ready_by = start_core().then(|| Instant::now() + CORE_START);
    let connect = |client: Client| loop {
        match CoreSocket::connected(&folders::socket(), client.clone()) {
            Err(_) if core_ready_by.is_some_and(|time| Instant::now() < time) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            link => return link.map(|link| Box::new(link) as Box<dyn CoreLink>),
        }
    };
    let (input, output) = (std::io::stdin().lock(), std::io::stdout());
    match server {
        Server::Speaking => {
            mcp::serve(&Speaking::new(&connect, &present_settings), input, output)?;
        }
        Server::Browsing => {
            let settings = present_settings().browser;
            let program = |name, command| Arc::new(PipedProgram::new(name, command));
            let programs = Programs {
                renderer: program("agent-web-renderer", settings.renderer_with("mcp")),
                browser_mcp: program("Browser MCP", settings.browser_mcp()),
                browser: Box::new(RenderersBrowser),
            };
            let browsing = Browsing::new(&connect, &present_settings, programs);
            let mut signals = EndSignals::new()?;
            std::thread::scope(|scope| {
                scope.spawn(|| browsing.tidy_up());
                // An agent may close the input, send a signal, or do one after the other.
                scope.spawn(|| {
                    signals.wait();
                    browsing.leave();
                    std::process::exit(0);
                });
                if let Err(err) = mcp::serve(&browsing, input, output) {
                    eprintln!("riggy: {err}");
                }
                browsing.leave();
                // The thread above still waits.
                std::process::exit(0);
            });
        }
    }
    Ok(())
}

/// Starts the core, asleep, unless it runs already. Returns whether it was started.
fn start_core() -> bool {
    if core_socket::answers(&folders::socket()) {
        return false;
    }
    child::riggy_program()
        .and_then(|program| child::start_detached(Command::new(program).arg("--asleep")))
        .inspect_err(|err| eprintln!("riggy: cannot start Riggy: {err}"))
        .is_ok()
}

fn settings() -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::open_settings(&mut link)?;
    Ok(())
}

fn show(state: Option<AgentState>) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::try_out(&mut link, state)?;
    Ok(())
}

fn repeat() -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::repeat(&mut link)?;
    Ok(())
}

fn say(text: String, language: Language) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::speak(&mut link, text, language)?;
    Ok(())
}
