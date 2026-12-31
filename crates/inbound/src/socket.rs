//! `riggy.sock`: the core's side. Every client gets a thread that reads its requests; a view gets a second one that sends it the events.

use std::fs::{File, TryLockError};
use std::io::{self, BufRead, BufReader, Lines, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Receiver;

use riggy_domain::agent::{AgentId, Caller};
use riggy_domain::messages::{Client, Event, PROTOCOL, Request};
use riggy_domain::ports::AgentEvents;
use riggy_services::{Riggy, Silence};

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

/// Serves the clients of `listener` for as long as the core runs.
pub fn serve(listener: &UnixListener, riggy: &Arc<Riggy>) {
    static NEXT_AGENT: AtomicU64 = AtomicU64::new(1);
    for stream in listener.incoming().flatten() {
        let riggy = riggy.clone();
        std::thread::spawn(move || {
            // A client that goes away in the middle of a message is no error.
            let _ = serve_client(
                stream,
                &riggy,
                AgentId(NEXT_AGENT.fetch_add(1, Ordering::Relaxed)),
            );
        });
    }
}

fn serve_client(stream: UnixStream, riggy: &Riggy, id: AgentId) -> io::Result<()> {
    let mut requests = BufReader::new(stream.try_clone()?).lines();
    match next_request(&mut requests)? {
        Some(Request::Hello {
            protocol: PROTOCOL,
            client,
            ancestors,
        }) => match client {
            Client::Agent(name) | Client::Browser(name) => {
                let caller = Caller {
                    id,
                    name,
                    ancestors,
                };
                let result = serve_agent(&stream, requests, riggy, &caller);
                riggy.left(id);
                result
            }
            Client::View => {
                let result = serve_view(&stream, requests, riggy, riggy.view_joined());
                riggy.view_left();
                result
            }
            Client::Settings => serve_view(&stream, requests, riggy, riggy.settings_joined()),
            Client::Terminal => serve_terminal(&stream, requests, riggy),
        },
        Some(Request::Hello { protocol, .. }) => send(
            &stream,
            &Event::Refused(format!(
                "This Riggy speaks version {PROTOCOL} of its protocol, not {protocol}; restart Riggy and your agent after an update"
            )),
        ),
        _ => send(
            &stream,
            &Event::Refused("The first message must be a hello".into()),
        ),
    }
}

fn serve_agent(
    stream: &UnixStream,
    mut requests: Lines<BufReader<UnixStream>>,
    riggy: &dyn AgentEvents,
    agent: &Caller,
) -> io::Result<()> {
    while let Some(request) = next_request(&mut requests)? {
        match request {
            Request::Speak(message) => {
                send(stream, &Event::Answer(riggy.spoke(agent, message)))?;
            }
            Request::ShowPage(page) => send(
                stream,
                &match riggy.shows(agent, page) {
                    Ok(answer) => Event::PageShown(answer),
                    Err(reason) => Event::Trouble(reason),
                },
            )?,
            Request::LastSaid => send(stream, &Event::LastSaid(riggy.last_said(agent)))?,
            _ => {}
        }
    }
    Ok(())
}

fn serve_terminal(
    stream: &UnixStream,
    mut requests: Lines<BufReader<UnixStream>>,
    riggy: &Riggy,
) -> io::Result<()> {
    while let Some(request) = next_request(&mut requests)? {
        match request {
            Request::Say { text, language } => follow(stream, riggy.say(&text, language))?,
            Request::Repeat => follow(stream, riggy.repeat())?,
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
            Request::Sleep => riggy.fall_asleep(),
            Request::Change(change) => riggy.change_settings(|settings| change.apply(settings)),
            Request::Dismiss(text) => riggy.dismiss(&text),
            Request::Word(change) => riggy.change_word(&change),
            Request::DownloadVoice => riggy.download_voice(),
            Request::StopDownload => riggy.stop_download(),
            Request::ChangeBrowser(change) => riggy.change_browser(&change),
            Request::LookForBrowsers => riggy.look_for_browsers(),
            Request::ShowBrowser => riggy.show_browser(),
            Request::Say { text, language } => {
                if let Err(silence) = riggy.say(&text, language) {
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

fn send(mut stream: &UnixStream, event: &Event) -> io::Result<()> {
    writeln!(stream, "{}", serde_json::to_string(event)?)
}

#[cfg(test)]
mod tests {
    use super::*;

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
