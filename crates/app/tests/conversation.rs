//! An agent works, asks and finishes. Everything between the agent and a view is real: the program that the agent starts, socket, core with the MCP server, settings files and the client of the speech server. Only the speech server and the loudspeakers are stand-ins.

use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use riggy_domain::language::Language;
use riggy_domain::messages::{Client, Event, McpServer, Servers};
use riggy_domain::ports::{
    Autostart, CoreLink, OtherSounds, Playback, SettingsStore, SoundOutput, ViewProgram,
};
use riggy_domain::settings::{Dimming, GraphicsCard, Settings};
use riggy_domain::speech::{Delivery, Loudness};
use riggy_inbound::mcp::{browsing::Programs, relay::relay};
use riggy_inbound::{command_line, socket};
use riggy_infrastructure::agent_browser::AgentsBrowser;
use riggy_infrastructure::clock::SystemClock;
use riggy_infrastructure::core_socket::{self, CoreSocket};
use riggy_infrastructure::files::agents::UsersAgentFiles;
use riggy_infrastructure::files::messages::MessagesInFile;
use riggy_infrastructure::files::settings::SettingsFiles;
use riggy_infrastructure::processes::agents::InstalledAgents;
use riggy_infrastructure::processes::tools::PipedProgram;
use riggy_infrastructure::search_engines::{self, SearchPage, SearxNg};
use riggy_infrastructure::speech_server::{QwenDownload, QwenServer};
use riggy_infrastructure::vpn::Vpns;
use riggy_infrastructure::web_pages::{self, PageReader};
use riggy_infrastructure::window_manager::Backstage;
use riggy_services::reading::Reader;
use riggy_services::{Ports, Riggy};
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "../../infrastructure/src/speech_server/fake.rs"]
mod fake_server;

struct Silence;

impl SoundOutput for Silence {
    fn playback(&self, _: Delivery, _: Sender<Loudness>) -> Result<Box<dyn Playback>, String> {
        Ok(Box::new(Silence))
    }
}

impl Playback for Silence {
    fn push(&mut self, _: &[f32]) {}
    fn finish(&mut self) {}
    fn played(&self) -> bool {
        true
    }
}

impl OtherSounds for Silence {
    fn is_offered(&self) -> bool {
        false
    }

    fn dim(&self, _: Option<Dimming>) {}
}

impl ViewProgram for Silence {
    fn run(&self, _: Option<GraphicsCard>) {}

    fn open_settings(&self) {}
}

impl Autostart for Silence {
    fn set(&self, _: bool) -> Result<(), String> {
        Ok(())
    }
}

fn speak(id: u32, state: &str, language: &str, text: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": "speak", "arguments": { "text": text, "language": language, "state": state } } })
}

#[test]
fn an_agent_works_asks_and_finishes() {
    let folder = std::env::temp_dir().join(format!("riggy-conversation-{}", std::process::id()));
    let server = fake_server::FakeServer::started();
    let store = Arc::new(SettingsFiles::new(folder.join("config")));
    let mut settings = Settings {
        set_up: true,
        ..Settings::default()
    };
    settings.speech.pause = 0.0;
    settings.speech.server = server.address();
    store.keep(&settings).unwrap();
    std::fs::write(
        folder.join("config/words.toml"),
        "[en]\nnginx = \"engine X\"",
    )
    .unwrap();

    let path = folder.join("riggy.sock");
    let listener = socket::listener(&path).unwrap();
    let search_pack = search_engines::pack(None, folder.join("pack"), folder.join("trial"));
    let search_pack = Arc::new(search_pack);
    let vpns = Arc::new(Vpns::new(folder.join("wireproxy"), folder.join("vpn")));
    let search_engines = Arc::new(SearxNg::new(
        search_pack.clone(),
        vpns.clone(),
        folder.join("search"),
        folder.join("log"),
    ));
    let browser = AgentsBrowser::new(&folder, &folder, Vec::new());
    let page_browser = web_pages::browser_pack(folder.join("browser"), folder.join("trial"));
    let page_browser = Arc::new(page_browser);
    let riggy = Riggy::started(
        Ports {
            store,
            server: Arc::new(QwenServer::new(folder.join("models"), folder.join("log"))),
            sound: Box::new(Silence),
            others: Box::new(Silence),
            view: Box::new(Silence),
            autostart: Box::new(Silence),
            download: Box::new(QwenDownload::new(folder.join("models"))),
            search: search_pack,
            plugins: Arc::new(web_pages::pack(folder.join("plugins"))),
            reader: page_browser.clone(),
            search_page: Box::new(SearchPage::new(search_engines.clone())),
            vpns: vpns.clone(),
            browser: Box::new(browser.clone()),
            agents: Box::new(InstalledAgents),
            agent_files: Box::new(UsersAgentFiles),
            messages: Box::new(MessagesInFile::new(folder.join("messages.jsonl"))),
            clock: Box::new(SystemClock),
            servers: Servers::default(),
        },
        false,
    );
    let nothing = Box::new(|_: &_| {
        Arc::new(PipedProgram::new(
            "Nothing",
            Vec::new(),
            std::env::temp_dir(),
        )) as _
    });
    let reader = PageReader::new(
        std::env::temp_dir().join("riggy-conversation-reader"),
        page_browser,
        Box::new(Vec::new),
        vpns,
        Box::new(|_, _| Err("there is none".into())),
        Backstage::new(&std::env::temp_dir(), "none"),
    );
    let reader = Arc::new(Reader::new(Box::new(reader), "en-US".into()));
    let programs = Programs::new(nothing, None, Box::new(browser), reader);
    let agents = Arc::new(socket::Agents::new(
        programs,
        search_engines,
        Box::new(|| unreachable!("nobody asks for a desktop")),
    ));
    std::thread::spawn(move || socket::serve(&listener, &riggy, &agents));

    let mut view = CoreSocket::connected(&path, Client::View).unwrap();
    // The view is known to the core once it has heard the present state.
    let first = view.event(Duration::from_secs(5)).unwrap();
    assert_eq!(first, Some(Event::Settings(Box::new(settings.clone()))));

    let connect = || core_socket::mcp_server(&path, McpServer::Speaking);
    let lines = [
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "clientInfo": { "name": "claude-code" } } }),
        speak(1, "working", "en", "I set up `nginx` v1.0 now."),
        speak(2, "question", "German", "Soll ich 2 Dateien löschen?"),
        speak(3, "dancing", "en", "Nobody hears this."),
        speak(4, "done", "en", "**Done** 🎉"),
    ];
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let mut output = Vec::new();
    // The agent leaves with the end of its input.
    relay(McpServer::Speaking, &connect, input.as_bytes(), &mut output).unwrap();
    let replies: Vec<Value> = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let answers: Vec<&Value> = replies[1..]
        .iter()
        .map(|reply| &reply["result"]["content"][0]["text"])
        .collect();
    assert_eq!(
        answers,
        [
            "Delivered.",
            "Delivered.",
            "Not delivered. Error: unknown state \"dancing\".",
            "Delivered."
        ]
    );

    // Waits behind the agent's texts, so everything has been said when it returns.
    let mut terminal = CoreSocket::connected(&path, Client::Terminal).unwrap();
    command_line::speak(&mut terminal, "The end".into(), Language::English).unwrap();

    let (mut shown, mut said) = (Vec::new(), Vec::new());
    let deadline = Instant::now() + Duration::from_secs(5);
    // The core notices on a thread of its own that the agent has left, possibly after the last text.
    while (said.len() < 4 || shown.len() < 5) && Instant::now() < deadline {
        match view.event(Duration::from_millis(100)).unwrap() {
            Some(Event::Shown(present)) => {
                let session = present.into_iter().next().map(|present| present.session);
                shown.push(session.map(|s| format!("{}: {}", s.name, s.state)));
            }
            Some(Event::Speaking {
                program,
                spoken: Some(spoken),
                ..
            }) => {
                let agent = spoken.agent.map(|_| "Claude Code");
                assert_eq!(program.as_deref(), agent);
                said.push(spoken.text);
            }
            _ => {}
        }
    }
    let session = |state: &str| Some(format!("Claude Code: {state}"));
    assert_eq!(
        shown,
        [
            None,
            session("working"),
            session("question"),
            session("done"),
            None
        ]
    );
    assert_eq!(
        said,
        [
            "I set up `nginx` v1.0 now.",
            "Soll ich 2 Dateien löschen?",
            "**Done** 🎉",
            "The end"
        ]
    );

    let asked: Vec<(String, String)> = server
        .asked()
        .iter()
        .map(|body| {
            let field = |name: &str| body[name].as_str().unwrap_or_default().to_owned();
            (field("language"), field("input"))
        })
        .filter(|(_, text)| !text.is_empty())
        .collect();
    let expected = [
        ("English", "I set up engine X version one point zero now."),
        ("German", "Soll ich zwei Dateien löschen?"),
        ("English", "Done."),
        ("English", "The end."),
    ];
    let expected = expected.map(|(language, text)| (language.to_owned(), text.to_owned()));
    assert!(asked.ends_with(&expected), "{asked:#?}");
    std::fs::remove_dir_all(folder).unwrap();
}
