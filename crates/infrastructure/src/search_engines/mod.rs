//! The search engines of the web, asked through [SearXNG](https://docs.searxng.org). Riggy starts it with the first search and ends it when nobody has searched for a while. It listens on a file that only this user can reach.

mod client;

use std::fs::File;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{ENGINES, Found, Query};
use serde_json::json;

use crate::files::replace;
use crate::processes::child::bound_child;
use crate::processes::tools;

/// How long SearXNG may take until it listens. It needs a second, but a slow disk much more.
const START_LIMIT: Duration = Duration::from_secs(30);
const START_WATCH: Duration = Duration::from_millis(50);
/// It ends when nobody has searched for this long.
const IDLE: Duration = Duration::from_secs(10 * 60);

pub struct SearxNg {
    /// The program with its arguments.
    command: Vec<String>,
    /// For its settings and its socket.
    folder: PathBuf,
    /// For what it reports.
    log: PathBuf,
    idle: Duration,
    running: Arc<Mutex<Option<Running>>>,
}

/// SearXNG while it runs.
struct Running {
    last_used: Instant,
    /// How many searches wait for an answer.
    open: usize,
    /// Its thread ends it as soon as this is gone.
    _end: Sender<()>,
}

impl SearxNg {
    pub fn new(command: Vec<String>, folder: PathBuf, log: PathBuf) -> Self {
        Self {
            command,
            folder,
            log,
            idle: IDLE,
            running: Arc::default(),
        }
    }

    fn socket(&self) -> PathBuf {
        self.folder.join("searxng.sock")
    }

    /// Sees to it that SearXNG runs and stays for this search. Others that come meanwhile wait until it is ready.
    fn used(&self) -> Result<Use<'_>, String> {
        let mut running = self.running.lock().unwrap();
        // Nothing listens any more if it has crashed.
        if running.is_none() || UnixStream::connect(self.socket()).is_err() {
            *running = None;
            *running = Some(self.started()?);
        }
        if let Some(running) = running.as_mut() {
            running.open += 1;
        }
        Ok(Use(&self.running))
    }

    fn started(&self) -> Result<Running, String> {
        let fault = |err: std::io::Error| err.to_string();
        let settings = self.folder.join("searxng.json");
        std::fs::create_dir_all(&self.folder).map_err(fault)?;
        // JSON is YAML too.
        replace(&settings, &settings_text()).map_err(fault)?;
        let _ = std::fs::remove_file(self.socket());
        let mut command = tools::command(&self.command)
            .map_err(|_| "SearXNG, the program behind it, is not installed".to_owned())?;
        let log = File::create(&self.log).map_err(fault)?;
        command
            .env("SEARXNG_SETTINGS_PATH", &settings)
            .env(
                "SEARXNG_BIND_ADDRESS",
                format!("unix://{}", self.socket().display()),
            )
            // Where it keeps what it knows about the engines.
            .env("TMPDIR", &self.folder)
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(fault)?)
            .stderr(log);
        let (sender, ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let (socket, running, idle) = (self.socket(), self.running.clone(), self.idle);
        // The program ends with the thread that has started it, so that one waits for its end.
        std::thread::spawn(move || {
            let mut child = match start(&mut command, &socket) {
                Ok(child) => child,
                Err(reason) => {
                    let _ = sender.send(Err(reason));
                    return;
                }
            };
            let _ = sender.send(Ok(()));
            // Until it is replaced or nobody needs it any more.
            while ended.recv_timeout(idle / 10) == Err(mpsc::RecvTimeoutError::Timeout) {
                let mut running = running.lock().unwrap();
                let is_idle = |r: &Running| r.open == 0 && r.last_used.elapsed() >= idle;
                if running.as_ref().is_some_and(is_idle) {
                    *running = None;
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        ready.recv().map_err(|err| err.to_string())??;
        Ok(Running {
            last_used: Instant::now(),
            open: 0,
            _end: end,
        })
    }
}

impl SearchEngines for SearxNg {
    fn ask(&self, query: &Query, engines: &[&str]) -> Result<Found, String> {
        let _use = self.used()?;
        client::ask(&self.socket(), query, engines)
    }
}

/// A search that waits for its answer.
struct Use<'a>(&'a Mutex<Option<Running>>);

impl Drop for Use<'_> {
    fn drop(&mut self) {
        if let Some(running) = self.0.lock().unwrap().as_mut() {
            running.open = running.open.saturating_sub(1);
            running.last_used = Instant::now();
        }
    }
}

/// Starts SearXNG and returns once it listens.
fn start(command: &mut Command, socket: &PathBuf) -> Result<Child, String> {
    let mut child = bound_child(command).map_err(|err| err.to_string())?;
    let until = Instant::now() + START_LIMIT;
    loop {
        if UnixStream::connect(socket).is_ok() {
            return Ok(child);
        }
        if let Ok(Some(status)) = child.try_wait() {
            return Err(format!("SearXNG has ended with {status}"));
        }
        if Instant::now() > until {
            let _ = child.kill();
            let _ = child.wait();
            return Err("SearXNG does not start".into());
        }
        std::thread::sleep(START_WATCH);
    }
}

/// SearXNG's settings. It knows only the engines of Riggy, and none is asked unless Riggy names it: for an engine that it does not know it would ask its usual ones instead, among them those that the user has switched off.
fn settings_text() -> String {
    let keys = ENGINES.iter().flat_map(|engine| engine.keys);
    let keys: Vec<_> = keys.collect();
    let engines = keys
        .iter()
        .map(|key| json!({ "name": key, "disabled": true, "inactive": false }));
    // A blocked engine is asked again after minutes, instead of an hour or, with some captchas, 15 days.
    let blocked_for = json!({
        "SearxEngineCaptcha": 600,
        "cf_SearxEngineCaptcha": 600,
        "recaptcha_SearxEngineCaptcha": 600,
        "cf_SearxEngineAccessDenied": 180,
    });
    let settings = json!({
        "use_default_settings": { "engines": { "keep_only": keys } },
        // It wants one of its own, though nobody but Riggy reaches it.
        "server": { "secret_key": "riggy", "limiter": false, "image_proxy": false },
        "search": { "formats": ["json"], "suspended_times": blocked_for },
        "engines": engines.collect::<Vec<_>>(),
    });
    settings.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers every request with one result, and says in it which engines it was asked for.
    const FAKE: &str = r#"
import json, os, socketserver, urllib.parse
from http.server import BaseHTTPRequestHandler

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        asked = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(self.path).query))
        hit = {"title": asked["q"], "url": "https://example.org", "content": asked["engines"], "publishedDate": "2026-12-31T08:00:00"}
        body = json.dumps({"results": [hit], "unresponsive_engines": [["brave", "CAPTCHA"]]}).encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(body)
    def address_string(self):
        return "riggy"

socketserver.ThreadingUnixStreamServer(os.environ["SEARXNG_BIND_ADDRESS"].removeprefix("unix://"), Handler).serve_forever()
"#;

    fn searxng(name: &str, command: &[&str]) -> SearxNg {
        let folder = std::env::temp_dir().join(format!("riggy-{name}-{}", std::process::id()));
        let command = command.iter().map(|&word| word.into()).collect();
        std::fs::create_dir_all(&folder).unwrap();
        SearxNg::new(command, folder.clone(), folder.join("searxng.log"))
    }

    fn query() -> Query {
        Query {
            words: "Größe & mehr".into(),
            ..Query::default()
        }
    }

    #[test]
    fn it_runs_while_it_is_needed() {
        let mut searxng = searxng("search", &["python3", "-c", FAKE]);
        if tools::command(&searxng.command).is_err() {
            eprintln!("Without Python this is not tested.");
            return;
        }
        searxng.idle = Duration::from_millis(300);
        for _ in 0..2 {
            let found = std::thread::scope(|scope| {
                let searches =
                    [0; 3].map(|_| scope.spawn(|| searxng.ask(&query(), &["brave", "mojeek"])));
                searches.map(|search| search.join().unwrap().unwrap())
            });
            for Found { hits, silent } in found {
                assert_eq!(hits[0].title, "Größe & mehr");
                assert_eq!(hits[0].excerpt, "brave,mojeek");
                assert_eq!(hits[0].date.as_deref(), Some("2026-12-31"));
                assert_eq!(silent[0].reason, "CAPTCHA");
            }
            assert!(searxng.running.lock().unwrap().is_some());
            let until = Instant::now() + Duration::from_secs(10);
            while UnixStream::connect(searxng.socket()).is_ok() {
                assert!(Instant::now() < until, "it does not end");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn a_missing_or_broken_program_is_named() {
        let missing = searxng("no-search", &["riggy-no-such-program"]);
        let reason = missing.ask(&query(), &["brave"]).unwrap_err();
        assert!(reason.contains("not installed"));
        std::fs::remove_dir_all(missing.folder).unwrap();
        let broken = searxng("broken-search", &["false"]);
        let reason = broken.ask(&query(), &["brave"]).unwrap_err();
        assert!(reason.contains("has ended"));
        std::fs::remove_dir_all(broken.folder).unwrap();
    }

    #[test]
    fn searxng_knows_only_the_engines_of_riggy() {
        let settings: serde_json::Value = serde_json::from_str(&settings_text()).unwrap();
        let kept = &settings["use_default_settings"]["engines"]["keep_only"];
        assert_eq!(kept[0], "google cse");
        let engines = settings["engines"].as_array().unwrap();
        assert_eq!(engines.len(), kept.as_array().unwrap().len());
        assert!(engines.iter().all(|engine| engine["disabled"] == true));
    }
}
