//! The program `riggy`: chooses the adapters and starts the core, or what passes on between an agent and the core.

use std::ffi::OsStr;
use std::io::BufReader;
use std::process::{Command, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::language::Language;
use riggy_domain::messages::{Client, Event, McpServer, Request, Servers};
use riggy_domain::ports::{AgentBrowser, AgentFiles, CoreLink, SettingsStore};
use riggy_domain::search::Query;
use riggy_domain::settings::Settings;
use riggy_inbound::command_line::{self, Invocation, USAGE};
use riggy_inbound::mcp::browsing::{self, Programs};
use riggy_inbound::mcp::relay::relay;
use riggy_inbound::mcp::{desktop, library, roles, searching, speaking};
use riggy_inbound::socket::{self, Agents};
use riggy_inbound::tray;
use riggy_infrastructure::agent_browser::{self, AgentsBrowser};
use riggy_infrastructure::clock::SystemClock;
use riggy_infrastructure::core_socket::{self, CoreSocket};
use riggy_infrastructure::desktop::autostart::AutostartEntry;
use riggy_infrastructure::desktop::{FreeDesktop, old_kwin_script};
use riggy_infrastructure::files::agents::UsersAgentFiles;
use riggy_infrastructure::files::folders;
use riggy_infrastructure::files::messages::MessagesInFile;
use riggy_infrastructure::files::settings::SettingsFiles;
use riggy_infrastructure::packs::Pack;
use riggy_infrastructure::processes::agents::InstalledAgents;
use riggy_infrastructure::processes::child;
use riggy_infrastructure::processes::graphics;
use riggy_infrastructure::processes::signals::{EndSignals, end_this_program};
use riggy_infrastructure::processes::tools::{self, PipedProgram};
use riggy_infrastructure::processes::view::GodotView;
use riggy_infrastructure::search_engines::{self, SearchPage, SearxNg};
use riggy_infrastructure::sound::Loudspeakers;
use riggy_infrastructure::sound::others::{self, PipeWireStreams};
use riggy_infrastructure::speech_server::{QwenDownload, QwenServer};
use riggy_infrastructure::vpn::Vpns;
use riggy_infrastructure::web_pages::{self, HandsInBrowser, PageReader};
use riggy_infrastructure::window_manager::Backstage;
use riggy_services::reading::{Reader, is_check_title};
use riggy_services::{Ports, Riggy};

/// How long a core that was just started may take until it listens.
const CORE_START: Duration = Duration::from_secs(5);

/// How long a Riggy that quits may take to close what the agents have opened.
const CORE_END: Duration = Duration::from_secs(5);

/// How often to look whether the user has edited the settings.
const SETTINGS_WATCH: Duration = Duration::from_secs(2);

fn main() -> ExitCode {
    let result = match command_line::invocation(std::env::args()) {
        Ok(Invocation::Core { asleep }) => core(asleep),
        Ok(Invocation::Settings) => settings(),
        Ok(Invocation::Browse(url)) => browse(url),
        Ok(Invocation::Search(query)) => search(query),
        Ok(Invocation::Dim) => {
            others::dim_until_the_input_ends(BufReader::new(std::io::stdin())).map_err(Into::into)
        }
        Ok(Invocation::WatchBrowser) => {
            agent_browser::watch(std::io::stdin().lock()).map_err(Into::into)
        }
        Ok(Invocation::HoldCodex) => hold_codex(),
        Ok(Invocation::Mcp(server)) => mcp_server(server),
        Ok(Invocation::Say {
            agent,
            text,
            language,
        }) => say(agent, text, language),
        Ok(Invocation::Repeat(agent)) => repeat(agent),
        Ok(Invocation::Show { agent, state }) => show(match agent {
            Some(agent) => Request::TryAs { agent, state },
            None => Request::Try(state),
        }),
        Ok(Invocation::Appear(agent)) => show(Request::Appear(agent)),
        Ok(Invocation::WaitForReports(employer)) => wait(Request::WaitForReports(employer)),
        Ok(Invocation::WaitForTasks(employee)) => wait(Request::WaitForTasks(employee)),
        Ok(Invocation::McpHelp(server)) => {
            let help = match server {
                McpServer::Speaking => speaking::help(&present_settings()),
                McpServer::Browsing => browsing::help(),
                McpServer::Searching => searching::help(),
                McpServer::Delegating => roles::help(),
                McpServer::Desktop => desktop::help(),
                McpServer::Library => {
                    let settings = present_settings();
                    let skills = UsersAgentFiles.skills(settings.skills.folder());
                    library::help(&settings, &skills)
                }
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
    let search_pack = Arc::new(search_pack());
    let vpns = Arc::new(Vpns::new(
        child::own_program("wireproxy"),
        folders::runtime().join("vpn"),
    ));
    let browser = agents_browser().with_vpns(vpns.clone());
    let search_engines = Arc::new(search_engines(search_pack.clone(), vpns.clone()));
    let plugins = Arc::new(web_pages::pack(folders::data().join("riggy/plugins")));
    let reader = Arc::new(web_pages::browser_pack(
        folders::data().join("riggy/browser"),
        folders::runtime().join("reader/trial"),
    ));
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
            )),
            autostart: Box::new(AutostartEntry::new(
                folders::config().join("autostart"),
                app_image.clone().map(Into::into),
            )),
            download: Box::new(QwenDownload::new(models)),
            search: search_pack,
            plugins: plugins.clone(),
            reader: reader.clone(),
            search_page: Box::new(SearchPage::new(search_engines.clone())),
            vpns: vpns.clone(),
            browser: Box::new(browser.clone()),
            agents: Box::new(InstalledAgents),
            agent_files: Box::new(UsersAgentFiles),
            messages: Box::new(MessagesInFile::new(folders::state().join("messages.jsonl"))),
            clock: Box::new(SystemClock),
            servers: servers(app_image.as_deref()),
        },
        asleep,
    );
    let backstage = Backstage::new(&folders::runtime(), agent_browser::WINDOW);
    let browsing = programs(plugins, reader, vpns, browser, backstage.clone());
    let agents = Arc::new(Agents::new(browsing, search_engines, new_desktop()));
    let (leaving, mut signals) = (agents.clone(), EndSignals::new()?);
    std::thread::spawn(move || {
        signals.wait();
        backstage.end();
        leaving.dismiss(CORE_END);
        std::process::exit(0);
    });
    let in_tray = riggy.clone();
    std::thread::spawn(move || tray::run(&in_tray, &FreeDesktop::new(), end_this_program));
    let watching = riggy.clone();
    std::thread::spawn(move || {
        watching.look_for_browsers();
        loop {
            for _ in 0..4 {
                std::thread::sleep(SETTINGS_WATCH / 4);
                watching.look_around();
                watching.look_after_rules();
                watching.calm_down();
                watching.take_leave();
            }
            watching.read_settings();
            watching.forget_old_messages();
        }
    });
    socket::serve(&listener, &riggy, &agents);
    Ok(())
}

/// How agents start the MCP servers, from the AppImage if Riggy runs from one.
fn servers(app_image: Option<&OsStr>) -> Servers {
    let command = |words: &[&str]| words.iter().map(|&word| word.into()).collect();
    match app_image.map(OsStr::to_string_lossy) {
        Some(file) => Servers {
            speaking: command(&[&file, "mcp"]),
            browsing: command(&[&file, "mcp", "browser"]),
            searching: command(&[&file, "mcp", "search"]),
            library: command(&[&file, "mcp", "library"]),
            delegating: command(&[&file, "mcp", "agents"]),
            desktop: command(&[&file, "mcp", "desktop"]),
        },
        None => Servers {
            speaking: command(&["riggy", "mcp"]),
            browsing: command(&["riggy", "mcp", "browser"]),
            searching: command(&["riggy", "mcp", "search"]),
            library: command(&["riggy", "mcp", "library"]),
            delegating: command(&["riggy", "mcp", "agents"]),
            desktop: command(&["riggy", "mcp", "desktop"]),
        },
    }
}

/// The settings for a client, which leaves complaints about the file to the core.
fn present_settings() -> Settings {
    settings_files().settings().unwrap_or_default()
}

/// Passes on what the agent and its server in the core say to each other.
fn mcp_server(server: McpServer) -> Outcome {
    // Only now and never later: a Riggy that the user quits stays quit.
    let core_ready_by = start_core().then(|| Instant::now() + CORE_START);
    let connect = || loop {
        match core_socket::mcp_server(&folders::socket(), server) {
            Err(_) if core_ready_by.is_some_and(|time| Instant::now() < time) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            pipes => return pipes,
        }
    };
    relay(server, &connect, std::io::stdin().lock(), std::io::stdout())?;
    Ok(())
}

/// The browser of the agents. A Riggy of its own ends it, which outlives this one.
fn agents_browser() -> AgentsBrowser {
    let riggy = child::riggy_program().unwrap_or_else(|_| "riggy".into());
    let cache = folders::cache();
    AgentsBrowser::new(
        &folders::config(),
        cache.parent().unwrap_or(&cache),
        vec![riggy.into(), "watch-browser".into()],
    )
}

/// The programs behind the browser tools.
fn programs(
    plugins: Arc<Pack>,
    reader: Arc<Pack>,
    vpns: Arc<Vpns>,
    browser: AgentsBrowser,
    backstage: Backstage,
) -> Programs {
    let own = folders::config().join("riggy/plugins");
    let program = |name, command| Arc::new(PipedProgram::new(name, command, folders::cache()));
    let devtools_address = || -> web_pages::AgentBrowser {
        let browser = browser.clone();
        Box::new(move |settings, url| match url {
            Some((url, requested)) => browser.devtools_for(settings, url, requested),
            None => browser.devtools_address(settings),
        })
    };
    let checking = browser.clone();
    let hands = HandsInBrowser::new(
        devtools_address(),
        move |url| checking.check_address(url),
        backstage.clone(),
        is_check_title,
    );
    Programs::new(
        Box::new(move |settings| program("Browser MCP", settings.browser_mcp())),
        Some(Box::new(move || hands.for_agent())),
        Box::new(browser.clone()),
        Arc::new(Reader::new(
            Box::new(PageReader::new(
                folders::runtime().join("reader"),
                reader,
                Box::new(move || plugins.present().into_iter().chain([own.clone()]).collect()),
                vpns,
                devtools_address(),
                backstage,
            )),
            language(),
        )),
    )
}

/// The program that makes a desktop for an agent, from next to Riggy or in `PATH`. It shows its pictures to the agent, and never asks about windows of the user, which it does not get to.
fn new_desktop() -> desktop::NewDesktop {
    let program = child::own_program("agent-kwin");
    let options = ["mcp", "--screenshot-images", "--live-consent", "refuse"];
    let command: Vec<String> = [&*program.to_string_lossy()]
        .into_iter()
        .chain(options)
        .map(Into::into)
        .collect();
    Box::new(move || {
        let program = PipedProgram::new("agent-kwin", command.clone(), folders::cache());
        Arc::new(program.with("KWIN_RENDER_NODES", graphics::cards_for_kwin()))
    })
}

/// The language of the desktop as websites understand it, such as `de-DE`.
fn language() -> String {
    let given = ["LC_ALL", "LC_MESSAGES", "LANG"];
    let given = given.iter().find_map(|name| {
        let value = std::env::var(name).ok()?;
        let code = value.split(['.', '@']).next()?.replace('_', "-");
        code.contains('-').then_some(code)
    });
    given.unwrap_or_else(|| "en-US".into())
}

/// SearXNG from the system, next to Riggy or in `PATH`, or the one that Riggy fetches.
fn search_pack() -> Pack {
    search_engines::pack(
        tools::installed(&child::own_program("searxng-run")),
        folders::data().join("riggy/search"),
        folders::runtime().join("search/trial"),
    )
}

fn search_engines(pack: Arc<Pack>, vpns: Arc<Vpns>) -> SearxNg {
    SearxNg::new(
        pack,
        vpns,
        folders::runtime().join("search"),
        folders::state().join("search.log"),
    )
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

fn browse(url: Option<String>) -> Outcome {
    let settings = present_settings();
    if !settings.vpn.signed_in_sites().is_empty()
        && let Ok(mut link) = CoreSocket::connected(&folders::socket(), Client::Terminal)
    {
        link.send(&Request::Browse(url))?;
        return match link.event(Duration::from_secs(45))? {
            Some(Event::Browsed) => Ok(()),
            Some(Event::Trouble(reason)) => Err(reason.into()),
            _ => Err("Riggy did not answer the request to open the agent browser".into()),
        };
    }
    let browser = agents_browser();
    browser.keep_vpn(&settings.vpn);
    browser
        .show(&settings.browser, url.as_deref())
        .map_err(Into::into)
}

fn show(request: Request) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::try_out(&mut link, request)?;
    Ok(())
}

fn repeat(agent: Option<AgentProgram>) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    command_line::repeat(&mut link, agent)?;
    Ok(())
}

fn search(query: Query) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    println!("{}", command_line::found(&mut link, query)?);
    Ok(())
}

fn wait(request: Request) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    println!("{}", command_line::news(&mut link, &request)?);
    Ok(())
}

/// Lets Codex end its turn, or not yet. Without a Riggy it just ends, as it does for everyone who does not use this.
fn hold_codex() -> Outcome {
    let Ok(mut link) = CoreSocket::connected(&folders::socket(), Client::Terminal) else {
        return Ok(());
    };
    if let Ok(Some(answer)) = command_line::held(&mut link, std::io::stdin().lock()) {
        println!("{answer}");
    }
    Ok(())
}

fn say(agent: Option<AgentProgram>, text: String, language: Language) -> Outcome {
    let mut link = CoreSocket::connected(&folders::socket(), Client::Terminal)?;
    match agent {
        Some(agent) => command_line::speak_as(&mut link, agent, text, language)?,
        None => command_line::speak(&mut link, text, language)?,
    }
    Ok(())
}
