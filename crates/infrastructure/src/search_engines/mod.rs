//! The search engines of the web, asked through [SearXNG](https://docs.searxng.org). Riggy starts it with the first search and ends it when nobody has searched for a while. It listens on a file that only this user can reach, and for the browser of the user also on a port, if they want that.

mod client;
mod page;
mod vpn;

use std::fs::File;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aws_lc_rs::rand;
use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{ENGINES, Found, Query, Way};
use serde_json::json;

pub use self::page::SearchPage;
use self::vpn::{Door, Vpn};
use crate::files::replace;
use crate::packs::{Origin, Pack, Release, Source};
use crate::processes::child::bound_child;

/// Whose signature counts on a SearXNG that Riggy fetches.
const KEY: &str = include_str!("pack.pub");
/// The program in the pack.
const PROGRAM: &str = "searxng-run";
/// How long SearXNG may take until it listens. It needs a second, but a slow disk much more.
const START_LIMIT: Duration = Duration::from_secs(30);
const START_WATCH: Duration = Duration::from_millis(50);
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
    /// The program that connects with the VPN.
    wireproxy: PathBuf,
    /// Called while it does not run.
    tidy: Box<dyn Fn() + Send + Sync>,
    /// For its settings and its socket.
    folder: PathBuf,
    /// For what it reports.
    log: PathBuf,
    idle: Duration,
    /// Whether the user searches with it too.
    in_browser: AtomicBool,
    running: Arc<Mutex<Option<Running>>>,
}

/// SearXNG while it runs.
struct Running {
    program: PathBuf,
    in_browser: bool,
    door: Door,
    vpn: Option<Vpn>,
    last_used: Instant,
    /// How many searches wait for an answer.
    open: usize,
    /// Its thread ends it as soon as this is gone.
    _end: Sender<()>,
}

/// For an agent, which passes it on to the user.
const MISSING: &str = "The program for it is not on this computer yet. The user can download it in Riggy's settings, on the page \"Search\"";

impl SearxNg {
    pub fn new(pack: Arc<Pack>, wireproxy: PathBuf, folder: PathBuf, log: PathBuf) -> Self {
        let tidied = pack.clone();
        Self {
            program: Box::new(move || {
                let of_system = || pack.of_system().map(Path::to_owned);
                let fetched = pack.present().map(|folder| folder.join(PROGRAM));
                fetched.or_else(of_system)
            }),
            wireproxy,
            tidy: Box::new(move || tidied.tidy()),
            folder,
            log,
            idle: IDLE,
            in_browser: AtomicBool::new(false),
            running: Arc::default(),
        }
    }

    fn socket(&self) -> PathBuf {
        socket(&self.folder)
    }

    /// Sees to it that SearXNG runs and stays for this search. Others that come meanwhile wait until it is ready.
    fn used(&self) -> Result<Use<'_>, String> {
        let mut running = self.running.lock().unwrap();
        let program = (self.program)().ok_or(MISSING)?;
        let in_browser = self.in_browser.load(Ordering::Relaxed);
        // A new version, or other settings, wait until no search needs the old ones any more.
        let is_old = |running: &Running| {
            (running.program != program || running.in_browser != in_browser) && running.open == 0
        };
        // Nothing listens any more if it has crashed.
        if running.as_ref().is_none_or(is_old) || UnixStream::connect(self.socket()).is_err() {
            *running = None;
            *running = Some(self.started(program, in_browser)?);
        }
        if let Some(running) = running.as_mut() {
            running.open += 1;
        }
        Ok(Use(&self.running))
    }

    /// Sees to it that the VPN of this file runs. It ends together with SearXNG.
    fn connect(&self, file: &str) -> Result<(), String> {
        let mut running = self.running.lock().unwrap();
        let running = running.as_mut().ok_or("SearXNG has ended")?;
        let serves = |vpn: &Vpn| vpn.serves(file, &running.door);
        if !running.vpn.as_ref().is_some_and(serves) {
            running.vpn = None;
            let vpn = Vpn::started(&self.wireproxy, file, &running.door, &self.folder)?;
            running.vpn = Some(vpn);
        }
        Ok(())
    }

    fn started(&self, program: PathBuf, in_browser: bool) -> Result<Running, String> {
        (self.tidy)();
        let door = Door::new()?;
        let mut command = command(&program, in_browser, &door, &self.folder, &self.log)?;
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
            program,
            in_browser,
            door,
            vpn: None,
            last_used: Instant::now(),
            open: 0,
            _end: end,
        })
    }
}

impl SearchEngines for SearxNg {
    fn ask(&self, query: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, String> {
        let _use = self.used()?;
        let Way::Vpn(file) = way else {
            return client::ask(&self.socket(), query, engines);
        };
        self.connect(file)?;
        let engines: Vec<_> = engines.iter().map(|key| through_vpn(key)).collect();
        let engines: Vec<_> = engines.iter().map(String::as_str).collect();
        let mut found = client::ask(&self.socket(), query, &engines)?;
        for engine in &mut found.silent {
            if let Some(key) = engine.engine.strip_suffix(THROUGH_VPN) {
                engine.engine = key.into();
            }
        }
        Ok(found)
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

fn socket(folder: &Path) -> PathBuf {
    folder.join("searxng.sock")
}

/// Whether this SearXNG starts and listens; `folder` is only for that.
fn trial(program: &Path, folder: &Path) -> Result<(), String> {
    let mut command = command(program, false, &Door::new()?, folder, &folder.join("log"))?;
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
    door: &Door,
    folder: &Path,
    log: &Path,
) -> Result<Command, String> {
    let fault = |err: std::io::Error| err.to_string();
    let settings = folder.join("searxng.json");
    // Nothing else may have written a log yet.
    for folder in [Some(folder), log.parent()].into_iter().flatten() {
        std::fs::create_dir_all(folder).map_err(fault)?;
    }
    // JSON is YAML too.
    replace(&settings, &settings_text(in_browser, door)?).map_err(fault)?;
    let _ = std::fs::remove_file(socket(folder));
    let log = File::create(log).map_err(fault)?;
    let mut command = Command::new(program);
    command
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

/// Each engine is there a second time under this name, which asks through the VPN. SearXNG remembers for each of the two on its own whether it is blocked.
const THROUGH_VPN: &str = " through vpn";
/// The first connection takes longer than SearXNG waits otherwise, in seconds.
const VPN_PATIENCE: u32 = 8;

fn through_vpn(key: &str) -> String {
    format!("{key}{THROUGH_VPN}")
}

/// SearXNG's settings for the engine `key` when it is asked through the VPN. Its own list, from which they come, knows each engine only once.
fn engine_through_vpn(key: &str, number: usize, door: &Door) -> serde_json::Value {
    let mut engine = json!({
        "name": through_vpn(key),
        "engine": key.replace(' ', "_"),
        "shortcut": format!("riggyvpn{number}"),
        "categories": ["general", "web"],
        "disabled": true,
        "timeout": VPN_PATIENCE,
        "proxies": { "all://": door.address() },
    });
    match key {
        "brave" => {
            engine["brave_category"] = "search".into();
            engine["time_range_support"] = true.into();
            engine["paging"] = true.into();
        }
        "qwant" => engine["qwant_categ"] = "web".into(),
        "startpage" => engine["startpage_categ"] = "web".into(),
        _ => {}
    }
    engine
}

/// SearXNG's settings. Agents name the engines that they ask, so none of them has to be on. It knows others only if the user searches with it too; then the usual ones are on, and the user chooses on SearXNG's own page, which keeps the choice in the browser.
fn settings_text(in_browser: bool, door: &Door) -> Result<String, String> {
    let keys = ENGINES.iter().flat_map(|engine| engine.keys);
    let keys: Vec<_> = keys.collect();
    let mut engines: Vec<_> = keys
        .iter()
        .map(|key| match in_browser {
            // Some have been taken out by SearXNG itself.
            true => json!({ "name": key, "inactive": false }),
            false => json!({ "name": key, "disabled": true, "inactive": false }),
        })
        .collect();
    engines.push(
        json!({ "name": NOBODY, "engine": "dummy", "shortcut": "riggynobody", "disabled": true }),
    );
    let through_vpn = keys.iter().enumerate();
    engines.extend(through_vpn.map(|(number, key)| engine_through_vpn(key, number, door)));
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

/// With it SearXNG signs addresses that it may fetch for its page.
fn secret() -> Result<String, String> {
    let mut bytes = [0; 32];
    rand::fill(&mut bytes).map_err(|_| "the system has no random numbers")?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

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
            wireproxy: folder.join("wireproxy"),
            tidy: Box::new(|| {}),
            log: folder.join("logs/searxng.log"),
            folder,
            idle: IDLE,
            in_browser: AtomicBool::new(false),
            running: Arc::default(),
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
                    scope.spawn(|| searxng.ask(&query(), &["brave", "mojeek"], Way::Direct))
                });
                searches.map(|search| search.join().unwrap().unwrap())
            });
            for Found { hits, silent } in found {
                assert_eq!(hits[0].title, "Größe & mehr");
                assert_eq!(hits[0].excerpt, "brave,mojeek,riggy nobody");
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

    /// Listens where its settings say, like wireproxy.
    const FAKE_WIREPROXY: &str = r#"#!/usr/bin/env python3
import re, socketserver, sys
text = open(sys.argv[-1]).read()
assert "WGConfig" in text
socketserver.TCPServer(("127.0.0.1", int(re.search(r"127.0.0.1:(\d+)", text)[1])), socketserver.BaseRequestHandler).serve_forever()
"#;

    #[test]
    fn the_vpn_runs_only_for_what_needs_it() {
        let searxng = searxng("vpn", Some("exec python3 \"${0%/*}/fake.py\""));
        if Command::new("python3").arg("--version").output().is_err() {
            eprintln!("Without Python this is not tested.");
            return;
        }
        let file = searxng.folder.join("proton # 1.conf");
        let program = |text: &str| {
            std::fs::write(&searxng.wireproxy, text).unwrap();
            let rights = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&searxng.wireproxy, rights).unwrap();
        };
        let ask = |way| searxng.ask(&query(), &["brave"], way);
        let vpn = || ask(Way::Vpn(file.to_str().unwrap()));
        let has_vpn = || {
            let running = searxng.running.lock().unwrap();
            running
                .as_ref()
                .is_some_and(|running| running.vpn.is_some())
        };
        program(FAKE_WIREPROXY);
        ask(Way::Direct).unwrap();
        assert!(!has_vpn());
        assert!(vpn().unwrap_err().contains("does not exist"));
        std::fs::write(&file, "[Interface]\n").unwrap();
        assert!(vpn().unwrap_err().contains("no WireGuard file"));
        let whole = "[Interface]\nPrivateKey = a\n[Peer]\nEndpoint = b\n";
        std::fs::write(&file, whole).unwrap();
        let found = vpn().unwrap();
        assert_eq!(found.hits[0].excerpt, "brave through vpn,riggy nobody");
        assert!(has_vpn());
        // Another file needs another connection, and this one cannot be made.
        program("#!/bin/sh\nexit 1\n");
        vpn().unwrap();
        std::fs::remove_file(&file).unwrap();
        let other = searxng.folder.join("other.conf");
        std::fs::write(&other, whole).unwrap();
        let reason = ask(Way::Vpn(other.to_str().unwrap())).unwrap_err();
        assert!(reason.contains("refused"), "{reason}");
        assert!(!has_vpn());
        *searxng.running.lock().unwrap() = None;
        std::fs::remove_dir_all(searxng.folder).unwrap();
    }

    #[test]
    fn a_missing_or_broken_program_is_named() {
        let missing = searxng("no-search", None);
        let reason = missing.ask(&query(), &["brave"], Way::Direct).unwrap_err();
        assert!(reason.contains("can download it"));
        std::fs::remove_dir_all(missing.folder).unwrap();
        let broken = searxng("broken-search", Some("exit 1"));
        let reason = broken.ask(&query(), &["brave"], Way::Direct).unwrap_err();
        assert!(reason.contains("has ended"));
        std::fs::remove_dir_all(broken.folder).unwrap();
    }

    #[test]
    fn searxng_knows_only_the_engines_of_riggy_unless_the_user_searches_too() {
        let settings = |in_browser| -> serde_json::Value {
            serde_json::from_str(&settings_text(in_browser, &Door::new().unwrap()).unwrap())
                .unwrap()
        };
        let for_agents = settings(false);
        let kept = &for_agents["use_default_settings"]["engines"]["keep_only"];
        assert_eq!(kept[0], "google cse");
        let engines = for_agents["engines"].as_array().unwrap();
        assert_eq!(engines.len(), 2 * kept.as_array().unwrap().len() + 1);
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
