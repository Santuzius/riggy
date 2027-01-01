use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use serde_json::Value;

use super::*;

/// A browser with folders of its own, which are deleted with this.
struct Scene {
    folder: PathBuf,
    browser: AgentsBrowser,
}

impl Scene {
    fn new(name: &str) -> Self {
        let folder =
            std::env::temp_dir().join(format!("riggy-agents-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let browser = AgentsBrowser::new(&folder.join("config"), &folder.join("cache"), Vec::new());
        Self { folder, browser }
    }

    fn write(&self, settings: &Value) {
        std::fs::create_dir_all(&self.browser.config).unwrap();
        let file = self.browser.config.join("settings.json");
        std::fs::write(file, settings.to_string()).unwrap();
    }
}

impl Drop for Scene {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// DevTools of a browser with one tab, over HTTP and over the WebSocket. Returns its port and the requests it got.
fn running_browser() -> (u16, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let heard = Arc::<Mutex<Vec<String>>>::default();
    let requests = heard.clone();
    std::thread::spawn(move || {
        let mut pages = vec![json!({"id": "1", "type": "page", "url": "https://a.org/"})];
        for stream in listener.incoming().flatten() {
            let mut first = [0; 22];
            stream.peek(&mut first).unwrap();
            if first.starts_with(b"GET /devtools/browser/") {
                let mut socket = tungstenite::accept(stream).unwrap();
                while let Ok(message) = socket.read() {
                    let Ok(request) = serde_json::from_slice::<Value>(&message.into_data()) else {
                        break;
                    };
                    requests.lock().unwrap().push(request.to_string());
                    if request["method"] == "Target.createTarget" {
                        let url = &request["params"]["url"];
                        pages.push(json!({"id": "2", "type": "page", "url": url}));
                    }
                    let reply = json!({"id": request["id"], "result": {}});
                    socket.send(reply.to_string().into()).unwrap();
                }
                continue;
            }
            let mut lines = BufReader::new(&stream).lines();
            let line = lines.next().unwrap().unwrap();
            while !lines.next().unwrap().unwrap().is_empty() {}
            let path = line.split(' ').nth(1).unwrap().to_owned();
            let body = match path.as_str() {
                "/json/version" => {
                    let address = format!("ws://127.0.0.1:{port}/devtools/browser/1");
                    json!({ "webSocketDebuggerUrl": address }).to_string()
                }
                "/json/list" => json!(pages).to_string(),
                _ => "closed".into(),
            };
            requests.lock().unwrap().push(path);
            let size = body.len();
            write!(
                &stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
            )
            .unwrap();
        }
    });
    (port, heard)
}

#[test]
fn the_folders_of_agent_web_renderer_stay_in_use() {
    let scene = Scene::new("folders");
    let config = scene.folder.join("config");
    assert_eq!(scene.browser.config, config.join("riggy/agent-browser"));
    std::fs::create_dir_all(config.join(WINDOW)).unwrap();
    let browser = AgentsBrowser::new(&config, &scene.folder, Vec::new());
    assert_eq!(browser.config, config.join(WINDOW));
    assert_eq!(browser.cache, scene.folder.join(WINDOW));
}

#[test]
fn a_browser_that_runs_is_used_and_its_mark_goes_again() {
    let scene = Scene::new("running");
    let (port, heard) = running_browser();
    scene.write(&json!({ "port": port, "browser": NONE }));
    let settings = BrowserSettings::default();
    let address = scene.browser.devtools_address(&settings).unwrap();
    assert_eq!(address, format!("ws://127.0.0.1:{port}/devtools/browser/1"));
    let mut marks = Vec::new();
    let mut work = |mark: &str| marks.push(mark.to_owned());
    scene.browser.while_marked(&settings, &mut work).unwrap();
    assert!(marks[0].starts_with(&format!("http://127.0.0.1:{port}/json/version?riggy=")));
    let heard = heard.lock().unwrap();
    let created = heard.iter().find(|request| request.contains(&marks[0]));
    assert!(created.unwrap().contains("\"background\":true"));
    assert_eq!(heard.last().unwrap(), "/json/close/2");
}

#[test]
fn without_a_browser_the_reason_is_told() {
    let scene = Scene::new("none");
    // A port where nothing listens.
    scene.write(&json!({ "port": 1, "browser": NONE }));
    let settings = BrowserSettings::default();
    let refused = scene.browser.devtools_address(&settings).unwrap_err();
    assert!(refused.contains("the user wants no"), "{refused}");
    assert!(scene.browser.show(&settings, None).is_err());
    scene.write(&json!({ "port": 1, "browser": "netscape" }));
    let unknown = scene.browser.devtools_address(&settings).unwrap_err();
    assert!(unknown.contains("netscape"), "{unknown}");
}

#[test]
fn choices_are_kept_next_to_what_riggy_does_not_know() {
    let scene = Scene::new("choices");
    scene.write(&json!({ "reading": "installed", "extensions_off": ["consent-o-matic"] }));
    let settings = BrowserSettings::default();
    let is_on = || {
        let choices = scene.browser.choices(&settings).unwrap();
        let extensions = choices.extensions.into_iter();
        extensions
            .map(|extension| (extension.key, extension.on))
            .collect::<Vec<_>>()
    };
    let (cookies, disguise) = ("consent-o-matic", "fingerprint-spoofer");
    assert_eq!(is_on(), [(cookies.into(), false), (disguise.into(), true)]);
    for (key, on) in [(cookies, true), (disguise, false)] {
        let change = BrowserChange::Extension {
            key: key.into(),
            on,
        };
        scene.browser.change(&settings, &change).unwrap();
    }
    assert_eq!(is_on(), [(cookies.into(), true), (disguise.into(), false)]);
    let none = BrowserChange::Use(NONE.into());
    scene.browser.change(&settings, &none).unwrap();
    let missing = BrowserChange::Use("netscape".into());
    assert!(scene.browser.change(&settings, &missing).is_err());
    let text = std::fs::read_to_string(scene.browser.config.join("settings.json")).unwrap();
    let written: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(
        written,
        json!({ "reading": "installed", "extensions_off": [disguise], "browser": NONE })
    );
}

#[test]
fn an_address_gets_its_beginning() {
    assert_eq!(completed("example.org"), "https://example.org");
    assert_eq!(completed("localhost:80/a"), "http://localhost:80/a");
    assert_eq!(completed("http://a.org"), "http://a.org");
    assert_eq!(completed("about:blank"), "about:blank");
}
