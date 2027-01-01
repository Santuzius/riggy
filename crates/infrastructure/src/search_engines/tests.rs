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
        vpns: Arc::new(vpns(&folder).unwrap_or_else(|| Vpns::new("none".into(), "none".into()))),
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
