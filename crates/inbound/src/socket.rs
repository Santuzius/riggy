//! `riggy.sock`: the core's side. Every client gets a thread that reads its requests; a view gets a second one that sends it the events. An agent talks to its [MCP server](crate::mcp) over the same socket.

use std::collections::HashMap;
use std::fs::{File, TryLockError};
use std::io::{self, BufRead, BufReader, Lines, Write};
use std::net::Shutdown;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use riggy_domain::agent::AgentId;
use riggy_domain::messages::{Client, Event, McpServer, PROTOCOL, Request};
use riggy_domain::ports::{AgentEvents, SearchEngines};
use riggy_domain::search::Fault;
use riggy_services::employees::Employees;
use riggy_services::search::search;
use riggy_services::{Riggy, Silence};
use serde_json::Value;

use crate::mcp::browsing::{Browsing, Programs};
use crate::mcp::desktop::{NewDesktop, OnDesktop};
use crate::mcp::library::Library;
use crate::mcp::roles::{self, Delegating};
use crate::mcp::searching::{self, Searching};
use crate::mcp::speaking::Speaking;
use crate::mcp::{self, Agent, Changes};

/// Makes this the only core on the socket at `path` for as long as the file is held; none if another one runs. The system lets go of it even after a crash.
pub fn only_core(path: &Path) -> io::Result<Option<File>> {
    private_folder(path)?;
    let lock = File::create(path.with_extension("lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// Creates the folder of the socket at `path` so that only this user can enter it.
fn private_folder(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    path.parent().map_or(Ok(()), |folder| {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)
    })
}

/// The socket at `path`, in a folder only this user can enter. A file left over from an earlier run is replaced, so the caller must hold the [`only_core`] lock.
pub fn listener(path: &Path) -> io::Result<UnixListener> {
    private_folder(path)?;
    match std::fs::remove_file(path) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => UnixListener::bind(path),
    }
}

/// The agents that are connected, and the programs behind their tools.
pub struct Agents {
    programs: Programs,
    search_engines: Arc<dyn SearchEngines>,
    new_desktop: NewDesktop,
    employees: Employees,
    connected: Mutex<HashMap<AgentId, Connected>>,
    one_left: Condvar,
}

struct Connected {
    stream: UnixStream,
    changes: Arc<Changes>,
}

impl Agents {
    pub fn new(
        programs: Programs,
        search_engines: Arc<dyn SearchEngines>,
        new_desktop: NewDesktop,
    ) -> Self {
        Self {
            programs,
            search_engines,
            new_desktop,
            employees: Employees::default(),
            connected: Mutex::default(),
            one_left: Condvar::new(),
        }
    }

    /// Takes the agent in. What it returns tells its server of changed settings.
    fn join(&self, agent: AgentId, stream: UnixStream) -> Arc<Changes> {
        let changes = Arc::<Changes>::default();
        let connected = Connected {
            stream,
            changes: changes.clone(),
        };
        self.connected.lock().unwrap().insert(agent, connected);
        changes
    }

    /// Lets the servers of all agents follow the settings, for as long as the core runs.
    fn follow_settings(self: &Arc<Self>, riggy: &Riggy) {
        for event in riggy.settings_joined() {
            if let Event::Settings(settings) = event {
                if settings.servers.browsing {
                    let agents = self.clone();
                    std::thread::spawn(move || agents.programs.learn(&settings.browser));
                }
                for connected in self.connected.lock().unwrap().values() {
                    connected.changes.tell();
                }
            }
        }
    }

    fn leave(&self, agent: AgentId) {
        self.connected.lock().unwrap().remove(&agent);
        self.one_left.notify_all();
    }

    /// Ends all connections before Riggy quits, and waits at most this long until everything the agents have opened is closed.
    pub fn dismiss(&self, patience: Duration) {
        let connected = self.connected.lock().unwrap();
        for agent in connected.values() {
            let _ = agent.stream.shutdown(Shutdown::Read);
        }
        let _ = self
            .one_left
            .wait_timeout_while(connected, patience, |connected| !connected.is_empty());
    }
}

/// Serves the clients of `listener` for as long as the core runs.
pub fn serve(listener: &UnixListener, riggy: &Arc<Riggy>, agents: &Arc<Agents>) {
    static NEXT_AGENT: AtomicU64 = AtomicU64::new(1);
    let (following, all) = (riggy.clone(), agents.clone());
    std::thread::spawn(move || all.follow_settings(&following));
    for stream in listener.incoming().flatten() {
        let (riggy, agents) = (riggy.clone(), agents.clone());
        std::thread::spawn(move || {
            let id = AgentId(NEXT_AGENT.fetch_add(1, Ordering::Relaxed));
            // A client that goes away in the middle of a message is no error.
            let _ = serve_client(&stream, &riggy, &agents, id);
        });
    }
}

fn serve_client(
    stream: &UnixStream,
    riggy: &Riggy,
    agents: &Agents,
    id: AgentId,
) -> io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let (client, ancestors) = match hello(&line) {
        Ok(client) => client,
        Err(reason) => return send(stream, &Event::Refused(reason)),
    };
    match client {
        Client::Agent(server) => {
            let agent = Agent::new(riggy, id, ancestors);
            let changes = agents.join(id, stream.try_clone()?);
            let result = serve_agent(stream, reader, riggy, agents, server, agent, &changes);
            // Once more, since a call may have ended after the agent had gone.
            riggy.left(id);
            agents.leave(id);
            result
        }
        Client::View => {
            let result = serve_view(stream, reader.lines(), riggy, riggy.view_joined());
            riggy.view_left();
            result
        }
        Client::Settings => {
            let result = serve_view(stream, reader.lines(), riggy, riggy.settings_joined());
            riggy.end_greeting();
            result
        }
        Client::Terminal => serve_terminal(stream, reader.lines(), riggy, agents),
    }
}

/// Runs the MCP server of one agent until the agent has gone.
fn serve_agent(
    stream: &UnixStream,
    requests: BufReader<UnixStream>,
    riggy: &Riggy,
    agents: &Agents,
    server: McpServer,
    agent: Agent,
    changes: &Changes,
) -> io::Result<()> {
    let settings = || riggy.settings();
    match server {
        McpServer::Speaking => {
            let speaking = Speaking::new(agent, &settings);
            mcp::serve(&speaking, changes, requests, stream)
        }
        McpServer::Browsing => {
            let browsing = Browsing::new(agent, &settings, &agents.programs);
            mcp::serve(&browsing, changes, requests, stream)
        }
        McpServer::Searching => {
            let searching = Searching::new(agent, &settings, &*agents.search_engines);
            mcp::serve(&searching, changes, requests, stream)
        }
        McpServer::Library => {
            let skills = || riggy.skills();
            let library = Library::new(agent, &settings, &skills);
            mcp::serve(&library, changes, requests, stream)
        }
        McpServer::Delegating => {
            let wakes_codex = || riggy.wakes_codex();
            let (employees, servers) = (&agents.employees, riggy.servers());
            let delegating = Delegating::new(agent, &settings, employees, servers, &wakes_codex);
            mcp::serve(&delegating, changes, requests, stream)
        }
        McpServer::Desktop => {
            let on_desktop = OnDesktop::new(agent, &settings, &agents.new_desktop);
            mcp::serve(&on_desktop, changes, requests, stream)
        }
    }
}

fn serve_terminal(
    stream: &UnixStream,
    mut requests: Lines<BufReader<UnixStream>>,
    riggy: &Riggy,
    agents: &Agents,
) -> io::Result<()> {
    let employees = &agents.employees;
    while let Some(request) = next_request(&mut requests)? {
        match request {
            Request::Search(query) => {
                let settings = riggy.settings();
                let (engines, vpn) = (&*agents.search_engines, &settings.vpn);
                let found = search(engines, &settings.search, vpn, &query);
                let answer = match found {
                    Ok(found) => Event::Found(searching::listed(&found, &query)),
                    Err(Fault::NeedsVpn(reason)) => Event::Trouble(format!(
                        "{reason} With \"through VPN\" at the end they are asked through yours."
                    )),
                    Err(reason) => Event::Trouble(reason.to_string()),
                };
                send(stream, &answer)?;
            }
            Request::Browse(address) => {
                let answer = match riggy.open_browser(address.as_deref()) {
                    Ok(()) => Event::Browsed,
                    Err(reason) => Event::Trouble(reason),
                };
                send(stream, &answer)?;
            }
            Request::WaitForReports(employer) => {
                roles::wait_for(employees, &employer, |news| {
                    send(stream, &Event::News(news)).is_ok()
                });
            }
            Request::WaitForTasks(employee) => {
                let is_there = || send(stream, &Event::NoNews).is_ok();
                let news = roles::wait_for_tasks(employees, &employee, is_there);
                send(stream, &Event::News(news))?;
            }
            Request::HoldCodex(thread) => {
                let is_there = || send(stream, &Event::NoNews).is_ok();
                let news = roles::hold(employees, riggy, &thread, is_there);
                send(stream, &Event::News(news))?;
            }
            Request::Say { text, language } => follow(stream, riggy.say(&text, language))?,
            Request::SayAs {
                agent,
                text,
                language,
            } => follow(stream, riggy.say_as(agent, &text, language))?,
            Request::Appear(agent) => {
                riggy.appear(agent);
                send(stream, &Event::Trying)?;
            }
            Request::TryAs { agent, state } => {
                riggy.try_as(agent, state);
                send(stream, &Event::Trying)?;
            }
            Request::Repeat(agent) => follow(stream, riggy.repeat(agent))?,
            Request::OpenSettings => {
                riggy.open_settings();
                send(stream, &Event::OpenSettings)?;
            }
            Request::Try(state) => {
                riggy.try_out(state);
                send(stream, &Event::Trying)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Tells the client that its text will be spoken and when it has been played, or why it will not be.
fn follow(stream: &UnixStream, played: Result<Receiver<()>, Silence>) -> io::Result<()> {
    match played {
        Ok(played) => {
            send(stream, &Event::Saying)?;
            // It ends without a message.
            let _ = played.recv();
            send(stream, &Event::Played)
        }
        Err(silence) => send(stream, &Event::Trouble(silence.to_string())),
    }
}

fn serve_view(
    stream: &UnixStream,
    mut requests: Lines<BufReader<UnixStream>>,
    riggy: &Riggy,
    events: Receiver<Event>,
) -> io::Result<()> {
    let sender = stream.try_clone()?;
    std::thread::spawn(move || {
        events
            .into_iter()
            .try_for_each(|event| send(&sender, &event))
    });
    while let Some(request) = next_request(&mut requests)? {
        match request {
            Request::Show(view) => riggy.show(view),
            Request::Change(change) => riggy.change_settings(|settings| change.apply(settings)),
            Request::Dismiss(text) => riggy.dismiss(&text),
            Request::Word(change) => riggy.change_word(&change),
            Request::DownloadVoice => riggy.download_voice(),
            Request::StopDownload => riggy.stop_download(),
            Request::UpdateSearch => riggy.update_search(),
            Request::StopSearchUpdate => riggy.stop_search_update(),
            Request::UpdatePlugins => riggy.update_plugins(),
            Request::StopPluginsUpdate => riggy.stop_plugins_update(),
            Request::UpdateReader => riggy.update_reader(),
            Request::StopReaderUpdate => riggy.stop_reader_update(),
            Request::ChangeBrowser(change) => riggy.change_browser(&change),
            Request::LookForBrowsers => riggy.look_for_browsers(),
            Request::ShowBrowser => riggy.show_browser(),
            Request::Greet(scene) => riggy.greet(&scene),
            Request::Welcome => riggy.welcome(),
            Request::EndGreeting => riggy.end_greeting(),
            Request::Export(file) => riggy.export(&file),
            Request::Import(file) => riggy.import(&file),
            Request::Reset => riggy.reset(),
            Request::Enter { agent, server } => riggy.enter(agent, server),
            Request::WakeCodex(is_on) => riggy.wake_codex(is_on),
            Request::Say { text, language } => {
                if let Err(silence) = riggy.say(&text, language) {
                    riggy.complain(silence.to_string());
                }
            }
            Request::Listen {
                agent,
                text,
                language,
            } => {
                if let Err(silence) = riggy.listen(agent, &text, language) {
                    riggy.complain(silence.to_string());
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// The next request the client sends, or none once it has gone.
fn next_request(lines: &mut Lines<BufReader<UnixStream>>) -> io::Result<Option<Request>> {
    lines
        .next()
        .map(|line| serde_json::from_str(&line?).map_err(io::Error::other))
        .transpose()
}

/// The client that says hello, or why the core does not work with it.
fn hello(line: &str) -> Result<(Client, Vec<u32>), String> {
    // The version first, since other versions may know other clients.
    let version = serde_json::from_str::<Value>(line)
        .ok()
        .and_then(|request| request["hello"]["protocol"].as_u64());
    match (version, serde_json::from_str(line)) {
        // Older relays only pass MCP lines. They never read the changed events.
        (
            Some(4..=7),
            Ok(Request::Hello {
                client: client @ Client::Agent(_),
                ancestors,
                ..
            }),
        ) => Ok((client, ancestors)),
        (Some(version), _) if version != u64::from(PROTOCOL) => Err(format!(
            "This Riggy speaks version {PROTOCOL} of its protocol, not {version}; restart Riggy and your agent after an update"
        )),
        (
            _,
            Ok(Request::Hello {
                client, ancestors, ..
            }),
        ) => Ok((client, ancestors)),
        _ => Err("The first message must be a hello".into()),
    }
}

fn send(mut stream: &UnixStream, event: &Event) -> io::Result<()> {
    writeln!(stream, "{}", serde_json::to_string(event)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clients_of_another_version_learn_why_they_are_refused() {
        let current = format!("version {PROTOCOL}");
        for protocol in 4..PROTOCOL {
            let relay = format!(
                r#"{{"hello":{{"protocol":{protocol},"client":{{"agent":"browsing"}},"ancestors":[7]}}}}"#
            );
            assert_eq!(
                hello(&relay),
                Ok((Client::Agent(McpServer::Browsing), vec![7]))
            );
            let view = format!(r#"{{"hello":{{"protocol":{protocol},"client":"view"}}}}"#);
            assert!(hello(&view).unwrap_err().contains(&current));
        }
        let view = format!(r#"{{"hello":{{"protocol":{PROTOCOL},"client":"view"}}}}"#);
        assert_eq!(hello(&view), Ok((Client::View, Vec::new())));
        // As Riggy 0.13 says it, with a client that no longer exists.
        let old = r#"{"hello":{"protocol":3,"client":{"browser":"Codex"}}}"#;
        assert!(hello(old).unwrap_err().contains(&current));
        assert!(hello("\"sleep\"").unwrap_err().contains("hello"));
        assert!(hello("").is_err());
    }

    #[test]
    fn only_one_core_runs_at_a_time() {
        let folder = std::env::temp_dir().join(format!("riggy-lock-{}", std::process::id()));
        let path = folder.join("riggy.sock");
        let first = only_core(&path).unwrap();
        assert!(first.is_some());
        assert!(only_core(&path).unwrap().is_none());
        drop(first);
        assert!(only_core(&path).unwrap().is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
