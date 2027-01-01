//! The search engines of the web, asked through [SearXNG](https://docs.searxng.org). Riggy starts it with the first search and ends it when nobody has searched for a while. It listens on a file that only this user can reach, and for the browser of the user also on a port, if they want that.

mod client;
mod page;

use std::fs::File;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{ARXIV, AskFailure, ENGINES, Found, Query, SOURCES};
use riggy_domain::vpn::Way;
use serde_json::json;

pub use self::page::SearchPage;
use crate::files::{folders, private_folder, replace_private};
use crate::packs::{Origin, Pack, Release, Source};
use crate::processes::child::bound_child;
use crate::vpn::{Vpns, secret};

/// Whose signature counts on a SearXNG that Riggy fetches.
const KEY: &str = include_str!("pack.pub");
/// The program in the pack.
const PROGRAM: &str = "searxng-run";
/// How long SearXNG may take until it listens. It needs a second, but a slow disk much more.
const START_LIMIT: Duration = Duration::from_secs(30);
const START_WATCH: Duration = Duration::from_millis(50);
/// How long a search waits for other searches to finish before it tries another VPN.
const CHANGE_WAIT: Duration = Duration::from_secs(2);
/// arXiv wants at most one request in this time, over one connection, from all programs of a user together: <https://info.arxiv.org/help/api/tou.html>.
const ARXIV_PAUSE: Duration = Duration::from_secs(3);
/// It ends when nobody has searched for this long.
const IDLE: Duration = Duration::from_secs(10 * 60);

/// SearXNG as a part of its own in `folder`, in use as soon as it is newer than the one of the system, if there is one. Each new version is tried in `trial_folder` first.
pub fn pack(of_system: Option<PathBuf>, folder: PathBuf, trial_folder: PathBuf) -> Pack {
    let origin = Origin {
        key: "searxng",
        name: "SearXNG",
        source: Source::Riggy(Release {
            address: "https://github.com/Santuzius/riggy/releases/download/searxng".into(),
            format: 1,
            ending: "-x86_64.tar.zst",
            signer: KEY.into(),
        }),
        is_needless: || false,
        trial: Arc::new(move |new| trial(&new.join(PROGRAM), &trial_folder)),
        runs: true,
    };
    Pack::new(origin, of_system, folder)
}

/// Which program answers searches at the moment, if there is one.
type Program = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;

pub struct SearxNg {
    program: Program,
    vpns: Arc<Vpns>,
    /// Called while it does not run.
    tidy: Box<dyn Fn() + Send + Sync>,
    /// For its settings and its socket.
    folder: PathBuf,
    /// For what it reports.
    log: PathBuf,
    idle: Duration,
    /// Whether the user searches with it too.
    in_browser: AtomicBool,
    shared: Arc<Shared>,
    /// When arXiv has answered last. Whoever asks it holds this meanwhile, so the others wait.
    arxiv: Mutex<Option<Instant>>,
}

#[derive(Default)]
struct Shared {
    running: Mutex<Option<Running>>,
    finished: Condvar,
}

/// SearXNG while it runs.
struct Running {
    program: PathBuf,
    in_browser: bool,
    /// The VPNs that it knows, by their files, and where it finds them.
    vpns: Vec<(PathBuf, String)>,
    last_used: Instant,
    /// How many searches wait for an answer.
    open: usize,
    /// Its thread ends it as soon as this is gone.
    thread: Option<(Sender<()>, JoinHandle<()>)>,
}

/// For an agent, which passes it on to the user.
const MISSING: &str = "The program for it is not on this computer yet. The user can download it in Riggy's settings, on the page \"Search\"";

impl SearxNg {
    pub fn new(pack: Arc<Pack>, vpns: Arc<Vpns>, folder: PathBuf, log: PathBuf) -> Self {
        let tidied = pack.clone();
        Self {
            program: Box::new(move || {
                let of_system = || pack.of_system().map(Path::to_owned);
                let fetched = pack.present().map(|folder| folder.join(PROGRAM));
                fetched.or_else(of_system)
            }),
            vpns,
            tidy: Box::new(move || tidied.tidy()),
            folder,
            log,
            idle: IDLE,
            in_browser: AtomicBool::new(false),
            shared: Arc::default(),
            arxiv: Mutex::default(),
        }
    }

    /// Waits until arXiv may be asked again, and keeps others from it until the answer is there.
    fn turn_at_arxiv(&self) -> Turn<'_> {
        let last = self.arxiv.lock().unwrap();
        if let Some(last) = *last {
            std::thread::sleep(ARXIV_PAUSE.saturating_sub(last.elapsed()));
        }
        Turn(last)
    }

    fn socket(&self) -> PathBuf {
        socket(&self.folder)
    }

    /// Sees to it that SearXNG runs and stays for this search.
    fn used(&self) -> Result<Use<'_>, AskFailure> {
        self.used_with(None, CHANGE_WAIT)
    }

    /// The alias must name both the file and its current proxy in the generation held by the search.
    fn used_with(
        &self,
        vpn: Option<(&Path, &str)>,
        patience: Duration,
    ) -> Result<Use<'_>, AskFailure> {
        let until = Instant::now() + patience;
        let mut running = self.shared.running.lock().unwrap();
        let number = |vpns: &[(PathBuf, String)]| {
            vpn.and_then(|(file, proxy)| {
                vpns.iter()
                    .position(|(known, address)| known == file && address == proxy)
            })
        };
        while let Some(active) = running.as_mut().filter(|r| r.open > 0) {
            let alias = number(&active.vpns);
            if vpn.is_none() || alias.is_some() {
                active.open += 1;
                return Ok(Use {
                    shared: &self.shared,
                    alias,
                });
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(AskFailure::Busy);
            }
            (running, _) = self.shared.finished.wait_timeout(running, left).unwrap();
        }

        let program = (self.program)().ok_or_else(|| AskFailure::Other(MISSING.into()))?;
        let in_browser = self.in_browser.load(Ordering::Relaxed);
        let vpns = self.vpns.addresses();
        let alias = number(&vpns);
        if vpn.is_some() && alias.is_none() {
            return Err(AskFailure::Busy);
        }
        let is_old = |active: &Running| {
            active.program != program || active.in_browser != in_browser || active.vpns != vpns
        };
        if running.as_ref().is_none_or(is_old) || UnixStream::connect(self.socket()).is_err() {
            *running = None;
            *running = Some(self.started(program, in_browser, vpns)?);
        }
        let active = running.as_mut().unwrap();
        active.open += 1;
        Ok(Use {
            shared: &self.shared,
            alias,
        })
    }

    fn started(
        &self,
        program: PathBuf,
        in_browser: bool,
        vpns: Vec<(PathBuf, String)>,
    ) -> Result<Running, String> {
        (self.tidy)();
        let mut command = command(&program, in_browser, &vpns, &self.folder, &self.log)?;
        let (sender, ready) = mpsc::channel();
        let (end, ended) = mpsc::channel::<()>();
        let (socket, shared, idle) = (self.socket(), Arc::downgrade(&self.shared), self.idle);
        // The program ends with the thread that has started it, so that one waits for its end.
        let thread = std::thread::spawn(move || {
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
                let Some(shared) = shared.upgrade() else {
                    break;
                };
                // Whoever holds the lock may already be waiting for this thread.
                let Ok(mut running) = shared.running.try_lock() else {
                    continue;
                };
                let is_idle = |r: &Running| r.open == 0 && r.last_used.elapsed() >= idle;
                if running.as_ref().is_some_and(is_idle) {
                    let _ = child.kill();
                    let _ = child.wait();
                    *running = None;
                    return;
                }
            }
            let _ = child.kill();
            let _ = child.wait();
        });
        ready.recv().map_err(|err| err.to_string())??;
        Ok(Running {
            program,
            in_browser,
            vpns,
            last_used: Instant::now(),
            open: 0,
            thread: Some((end, thread)),
        })
    }
}

/// The right to ask arXiv, until this is gone.
struct Turn<'a>(MutexGuard<'a, Option<Instant>>);

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        *self.0 = Some(Instant::now());
    }
}

impl SearchEngines for SearxNg {
    fn ask(&self, query: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, AskFailure> {
        let _turn = engines.contains(&ARXIV).then(|| self.turn_at_arxiv());
        let Way::Vpn(file) = way else {
            let _use = self.used()?;
            return Ok(client::ask(&self.socket(), query, engines)?);
        };
        // First the VPN, since SearXNG has to know where it is.
        let vpn = self.vpns.used(file)?;
        let path = folders::in_home(file.trim());
        let search = self.used_with(Some((&path, &vpn.address())), CHANGE_WAIT)?;
        let vpn = search.alias.ok_or(AskFailure::Busy)?;
        let engines: Vec<_> = engines.iter().map(|key| through_vpn(key, vpn)).collect();
        let engines: Vec<_> = engines.iter().map(String::as_str).collect();
        let mut found = client::ask(&self.socket(), query, &engines)?;
        for engine in &mut found.silent {
            if let Some((key, _)) = engine.engine.split_once(THROUGH_VPN) {
                engine.engine = key.into();
            }
        }
        Ok(found)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some((end, thread)) = self.thread.take() {
            drop(end);
            if thread.thread().id() != std::thread::current().id() {
                let _ = thread.join();
            }
        }
    }
}

/// A search that waits for its answer.
struct Use<'a> {
    shared: &'a Shared,
    alias: Option<usize>,
}

impl Drop for Use<'_> {
    fn drop(&mut self) {
        if let Some(running) = self.shared.running.lock().unwrap().as_mut() {
            running.open -= 1;
            running.last_used = Instant::now();
            if running.open == 0 {
                self.shared.finished.notify_all();
            }
        }
    }
}

fn socket(folder: &Path) -> PathBuf {
    folder.join("searxng.sock")
}

/// Whether this SearXNG starts and listens; `folder` is only for that.
fn trial(program: &Path, folder: &Path) -> Result<(), String> {
    let mut command = command(program, false, &[], folder, &folder.join("log"))?;
    let mut child = start(&mut command, &socket(folder))?;
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(folder);
    Ok(())
}

/// Starts SearXNG with Riggy's settings, which go into `folder` like its socket.
fn command(
    program: &Path,
    in_browser: bool,
    vpns: &[(PathBuf, String)],
    folder: &Path,
    log: &Path,
) -> Result<Command, String> {
    let fault = |err: std::io::Error| err.to_string();
    let settings = folder.join("searxng.json");
    // Nothing else may have written a log yet.
    private_folder(folder).map_err(fault)?;
    if let Some(parent) = log.parent() {
        std::fs::create_dir_all(parent).map_err(fault)?;
    }
    // JSON is YAML too.
    replace_private(&settings, &settings_text(in_browser, vpns)?).map_err(fault)?;
    let _ = std::fs::remove_file(socket(folder));
    let log = File::create(log).map_err(fault)?;
    let mut command = Command::new(program);
    command
        .env_remove("NO_PROXY")
        .env_remove("no_proxy")
        .env("SEARXNG_SETTINGS_PATH", &settings)
        .env(
            "SEARXNG_BIND_ADDRESS",
            format!("unix://{}", socket(folder).display()),
        )
        // Where it keeps what it knows about the engines.
        .env("TMPDIR", folder)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(fault)?)
        .stderr(log);
    Ok(command)
}

/// Starts SearXNG and returns once it listens.
fn start(command: &mut Command, socket: &Path) -> Result<Child, String> {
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

/// Asks nobody and finds nothing. Agents' searches name it along with the others: if SearXNG knew none of the engines they name, it would ask its usual ones instead, among them those that the user has switched off.
const NOBODY: &str = "riggy nobody";

/// Each engine is there once more for every VPN, under this name and the number of the VPN. SearXNG remembers for each of them on its own whether it is blocked.
const THROUGH_VPN: &str = " through vpn ";
/// The first connection takes longer than SearXNG waits otherwise, in seconds.
const VPN_PATIENCE: u32 = 8;
/// The same for the scientific sources, some of which are slow at times.
const SOURCE_PATIENCE: u32 = 12;

fn through_vpn(key: &str, vpn: usize) -> String {
    format!("{key}{THROUGH_VPN}{vpn}")
}

fn is_source(key: &str) -> bool {
    SOURCES.iter().any(|source| source.keys.contains(&key))
}

/// SearXNG's settings for the engine `key` when it is asked through this VPN. Its own list, from which they come, knows each engine only once.
fn engine_through_vpn(key: &str, vpn: usize, address: &str) -> serde_json::Value {
    let mut engine = json!({
        "name": through_vpn(key, vpn),
        "engine": key.replace(' ', "_"),
        "shortcut": format!("riggyvpn{vpn}{}", key.replace(' ', "")),
        "categories": ["general", "web"],
        "disabled": true,
        "timeout": if is_source(key) { SOURCE_PATIENCE } else { VPN_PATIENCE },
        "proxies": { "all://": address },
    });
    match key {
        "qwant" => engine["qwant_categ"] = "web".into(),
        "startpage" => engine["startpage_categ"] = "web".into(),
        _ => {}
    }
    engine
}

/// SearXNG's settings. Agents name the engines that they ask, so none of them has to be on. It knows others only if the user searches with it too; then the usual ones are on, and the user chooses on SearXNG's own page, which keeps the choice in the browser.
fn settings_text(in_browser: bool, vpns: &[(PathBuf, String)]) -> Result<String, String> {
    let keys = ENGINES.iter().chain(&SOURCES);
    let keys = keys.flat_map(|engine| engine.keys);
    let keys: Vec<_> = keys.collect();
    let mut engines: Vec<_> = keys
        .iter()
        .map(|key| {
            // Some have been taken out by SearXNG itself.
            let mut engine = json!({ "name": key, "inactive": false });
            if !in_browser {
                engine["disabled"] = true.into();
            }
            if is_source(key) {
                engine["timeout"] = SOURCE_PATIENCE.into();
            }
            engine
        })
        .collect();
    engines.push(
        json!({ "name": NOBODY, "engine": "dummy", "shortcut": "riggynobody", "disabled": true }),
    );
    for (vpn, (_, address)) in vpns.iter().enumerate() {
        engines.extend(keys.iter().map(|key| engine_through_vpn(key, vpn, address)));
    }
    let (known, formats) = if in_browser {
        let never = ["yandex", "yandex api", "yandex images", "yandex music"];
        (json!({ "remove": never }), json!(["html", "json"]))
    } else {
        (json!({ "keep_only": keys }), json!(["json"]))
    };
    // A blocked engine is asked again after minutes, instead of an hour or, with some captchas, 15 days.
    let blocked_for = json!({
        "SearxEngineCaptcha": 600,
        "cf_SearxEngineCaptcha": 600,
        "recaptcha_SearxEngineCaptcha": 600,
        "cf_SearxEngineAccessDenied": 180,
    });
    let settings = json!({
        "use_default_settings": { "engines": known },
        "server": { "secret_key": secret()?, "limiter": false, "image_proxy": false },
        "search": { "formats": formats, "suspended_times": blocked_for },
        "engines": engines,
    });
    Ok(settings.to_string())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::vpn::tests::{WHOLE, vpns};

    /// Answers every request with one result, and says in it which engines it was asked for.
    const FAKE: &str = r#"
import json, os, socketserver, urllib.parse
from http.server import BaseHTTPRequestHandler

class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        asked = dict(urllib.parse.parse_qsl(urllib.parse.urlparse(self.path).query))
        hit = {"title": asked["q"], "url": "https://example.org", "content": asked["engines"], "publishedDate": "2026-12-31T08:00:00"}
        body = json.dumps({"results": [hit], "unresponsive_engines": [["duckduckgo", "CAPTCHA"]]}).encode()
        self.send_response(200)
        self.end_headers()
        self.wfile.write(body)
    def address_string(self):
        return "riggy"

socketserver.ThreadingUnixStreamServer(os.environ["SEARXNG_BIND_ADDRESS"].removeprefix("unix://"), Handler).serve_forever()
"#;

    /// `script` is what the shell does instead of SearXNG; without one there is no program.
    pub(super) fn searxng(name: &str, script: Option<&str>) -> SearxNg {
        let folder = std::env::temp_dir().join(format!("riggy-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let program = script.map(|script| {
            let program = folder.join("program");
            std::fs::write(&program, format!("#!/bin/sh\n{script}\n")).unwrap();
            std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
            std::fs::write(folder.join("fake.py"), FAKE).unwrap();
            program
        });
        SearxNg {
            program: Box::new(move || program.clone()),
            vpns: Arc::new(
                vpns(&folder).unwrap_or_else(|| Vpns::new("none".into(), "none".into())),
            ),
            tidy: Box::new(|| {}),
            log: folder.join("logs/searxng.log"),
            folder,
            idle: IDLE,
            in_browser: AtomicBool::new(false),
            shared: Arc::default(),
            arxiv: Mutex::default(),
        }
    }

    fn query() -> Query {
        Query {
            words: "Größe & mehr".into(),
            ..Query::default()
        }
    }

    #[test]
    fn it_runs_while_it_is_needed() {
        let mut searxng = searxng("search", Some("exec python3 \"${0%/*}/fake.py\""));
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("Without Python this is not tested.");
            return;
        }
        searxng.idle = Duration::from_millis(300);
        for _ in 0..2 {
            let found = std::thread::scope(|scope| {
                let searches = [0; 3].map(|_| {
                    scope.spawn(|| searxng.ask(&query(), &["duckduckgo", "mojeek"], Way::Direct))
                });
                searches.map(|search| search.join().unwrap().unwrap())
            });
            for Found { hits, silent } in found {
                assert_eq!(hits[0].title, "Größe & mehr");
                assert_eq!(hits[0].excerpt, "duckduckgo,mojeek,riggy nobody");
                assert_eq!(hits[0].date.as_deref(), Some("2026-12-31"));
                assert_eq!(silent[0].reason, "CAPTCHA");
            }
            assert!(searxng.shared.running.lock().unwrap().is_some());
            let until = Instant::now() + Duration::from_secs(10);
            while UnixStream::connect(searxng.socket()).is_ok() {
                assert!(Instant::now() < until, "it does not end");
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn arxiv_gets_its_pause() {
        let searxng = searxng("search-arxiv", None);
        let since = Instant::now();
        drop(searxng.turn_at_arxiv());
        assert!(since.elapsed() < ARXIV_PAUSE);
        *searxng.arxiv.lock().unwrap() = Instant::now().checked_sub(ARXIV_PAUSE * 9 / 10);
        let since = Instant::now();
        drop(searxng.turn_at_arxiv());
        assert!(since.elapsed() >= ARXIV_PAUSE / 20);
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn engines_are_asked_through_each_vpn() {
        let searxng = searxng("search-vpn", Some("exec python3 \"${0%/*}/fake.py\""));
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("Without Python this is not tested.");
            return;
        }
        let ask = |file: &Path| {
            let way = Way::Vpn(file.to_str().unwrap());
            searxng.ask(&query(), &["duckduckgo"], way)
        };
        searxng.ask(&query(), &["duckduckgo"], Way::Direct).unwrap();
        for (number, name) in ["a.conf", "b.conf"].into_iter().enumerate() {
            let file = searxng.folder.join(name);
            std::fs::write(&file, WHOLE).unwrap();
            let found = ask(&file).unwrap();
            let asked = format!("duckduckgo through vpn {number},riggy nobody");
            assert_eq!(found.hits[0].excerpt, asked);
        }
        let missing = searxng.folder.join("missing.conf");
        let reason = ask(&missing).unwrap_err().to_string();
        assert!(reason.contains("does not exist"), "{reason}");
        *searxng.shared.running.lock().unwrap() = None;
        std::fs::remove_dir_all(&searxng.folder).unwrap();
    }

    #[test]
    fn a_new_vpn_waits_for_a_search_generation_that_knows_its_proxy() {
        let searxng = searxng("vpn-add", Some("exec python3 \"${0%/*}/fake.py\""));
        if Command::new("python3").arg("--version").output().is_err() {
            return;
        }
        let old = searxng.used().unwrap();
        let path = searxng.folder.join("a.conf");
        std::fs::write(&path, WHOLE).unwrap();
        let vpn = searxng.vpns.used(path.to_str().unwrap()).unwrap();
        let proxy = vpn.address();
        let wanted = Some((path.as_path(), proxy.as_str()));
        let held = Duration::from_millis(80);
        let since = Instant::now();
        assert!(matches!(
            searxng.used_with(wanted, held),
            Err(AskFailure::Busy)
        ));
        assert!(since.elapsed() >= held);
        let (start, started) = mpsc::channel();
        std::thread::scope(|scope| {
            let search = scope.spawn(|| {
                start.send(()).unwrap();
                let used = searxng.used_with(wanted, CHANGE_WAIT).unwrap();
                assert_eq!(used.alias, Some(0));
            });
            started.recv_timeout(CHANGE_WAIT).unwrap();
            drop(old);
            search.join().unwrap();
        });
        let ask = searxng
            .ask(&query(), &["duckduckgo"], Way::Vpn(path.to_str().unwrap()))
            .unwrap();
        assert_eq!(ask.hits[0].excerpt, "duckduckgo through vpn 0,riggy nobody");
        let old = searxng.used_with(wanted, CHANGE_WAIT).unwrap();
        let wrong = Some((path.as_path(), "socks5h://127.0.0.1:1"));
        assert!(matches!(
            searxng.used_with(wrong, held),
            Err(AskFailure::Busy)
        ));
        drop(old);
        drop(vpn);
        *searxng.shared.running.lock().unwrap() = None;
        drop(searxng.vpns);
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn child_proxy_bypasses_are_removed_and_settings_are_private() {
        let searxng = searxng("search-env", None);
        let program = command(
            Path::new("searxng-run"),
            false,
            &[],
            &searxng.folder,
            &searxng.log,
        )
        .unwrap();
        for name in ["NO_PROXY", "no_proxy"] {
            assert!(
                program
                    .get_envs()
                    .any(|(key, value)| key == name && value.is_none())
            );
        }
        assert_eq!(
            searxng.folder.metadata().unwrap().permissions().mode() & 0o777,
            0o700
        );
        let permissions = searxng
            .folder
            .join("searxng.json")
            .metadata()
            .unwrap()
            .permissions();
        assert_eq!(permissions.mode() & 0o777, 0o600);
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn a_missing_or_broken_program_is_named() {
        let missing = searxng("no-search", None);
        let reason = missing
            .ask(&query(), &["duckduckgo"], Way::Direct)
            .unwrap_err()
            .to_string();
        assert!(reason.contains("can download it"));
        std::fs::remove_dir_all(missing.folder).unwrap();
        let broken = searxng("broken-search", Some("exit 1"));
        let reason = broken
            .ask(&query(), &["duckduckgo"], Way::Direct)
            .unwrap_err()
            .to_string();
        assert!(reason.contains("has ended"));
        std::fs::remove_dir_all(broken.folder).unwrap();
    }

    #[test]
    fn searxng_knows_only_the_engines_of_riggy_unless_the_user_searches_too() {
        let vpns = [
            ("a.conf".into(), "socks5h://a".into()),
            ("b.conf".into(), "socks5h://b".into()),
        ];
        let settings = |in_browser| -> serde_json::Value {
            serde_json::from_str(&settings_text(in_browser, &vpns).unwrap()).unwrap()
        };
        let for_agents = settings(false);
        let kept = &for_agents["use_default_settings"]["engines"]["keep_only"];
        assert_eq!(kept[0], "google cse");
        let engines = for_agents["engines"].as_array().unwrap();
        assert_eq!(engines.len(), 3 * kept.as_array().unwrap().len() + 1);
        let shortcuts = engines
            .iter()
            .filter_map(|engine| engine["shortcut"].as_str());
        let different: std::collections::HashSet<_> = shortcuts.clone().collect();
        assert_eq!(different.len(), shortcuts.count());
        assert!(engines.iter().all(|engine| engine["disabled"] == true));
        let for_both = settings(true);
        let removed = &for_both["use_default_settings"]["engines"]["remove"];
        assert_eq!(removed[0], "yandex");
        assert_eq!(for_both["search"]["formats"][0], "html");
        assert_ne!(
            for_agents["server"]["secret_key"],
            for_both["server"]["secret_key"]
        );
    }
}
