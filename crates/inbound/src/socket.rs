//! `riggy.sock`: the core's side. Every client gets a thread that reads its requests; a view gets a second one that sends it the events.

use std::io::{self, BufRead, BufReader, Lines, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use riggy_domain::agent::AgentId;
use riggy_domain::messages::{Answer, Client, Event, PROTOCOL, Request};
use riggy_domain::ports::AgentEvents;
use riggy_services::Riggy;

/// The socket at `path`, in a folder only this user can enter. A file left over from an earlier run is replaced; the caller makes sure that no other core runs.
pub fn listener(path: &Path) -> io::Result<UnixListener> {
    use std::os::unix::fs::DirBuilderExt;
    if let Some(folder) = path.parent() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder)?;
    }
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
        }) => match client {
            Client::Agent(name) => {
                let result = serve_agent(&stream, requests, riggy, id, &name);
                riggy.left(id);
                result
            }
            Client::View => serve_view(&stream, requests, riggy),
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
    id: AgentId,
    name: &str,
) -> io::Result<()> {
    while let Some(request) = next_request(&mut requests)? {
        if let Request::Speak(message) = request {
            send(stream, &Event::Answer(riggy.spoke(id, name, message)))?;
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
        if let Request::Say { text, language } = request {
            let (answer, played) = riggy.say(&text, language);
            let speaking = answer == Answer::Speaking;
            send(stream, &Event::Answer(answer))?;
            if speaking {
                // It ends without a message.
                let _ = played.recv();
                send(stream, &Event::Played)?;
            }
        }
    }
    Ok(())
}

fn serve_view(
    stream: &UnixStream,
    mut requests: Lines<BufReader<UnixStream>>,
    riggy: &Riggy,
) -> io::Result<()> {
    let events = riggy.events();
    let sender = stream.try_clone()?;
    std::thread::spawn(move || {
        events
            .into_iter()
            .try_for_each(|event| send(&sender, &event))
    });
    while next_request(&mut requests)?.is_some() {}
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
