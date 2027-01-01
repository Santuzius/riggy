//! The browser for the agents: an installed one with a profile of its own, in which the user can sign in for them. It starts when it is needed, minimised, and ends by itself, see `ending`.
//!
//! It listens for DevTools on 127.0.0.1 only, but any program on this computer can use it there, and with it its sign-ins. The profile has a folder of its own because Chromium opens no such port on the usual one.
//!
//! [agent-web-renderer](https://github.com/Santuzius/agent-web-renderer) started it before version 0.17, and still does on computers without Riggy. Both can be used side by side: they share the port and, where agent-web-renderer has been used before, the folders.

mod choosing;
mod ending;
mod port;
mod vpn;
mod window;

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use riggy_domain::agent_browser::{BrowserChange, BrowserChoices, NONE};
use riggy_domain::ports::AgentBrowser;
use riggy_domain::settings::BrowserSettings;
use riggy_domain::vpn::VpnSettings;
use serde_json::json;

pub use self::ending::watch;
use self::ending::{State, Usage, Watched};
use self::port::{PATIENCE, Port};
use self::vpn::Routing;
use crate::processes::child::start_detached;
use crate::vpn::Vpns;
use crate::web_pages::devtools::DevTools;

/// What its window is called by the desktop, and its folders by agent-web-renderer.
pub const WINDOW: &str = "agent-web-renderer";

/// How long the browser may take until it answers.
const START: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_millis(100);

/// Cheap to clone; all clones are about the same browser.
#[derive(Clone)]
pub struct AgentsBrowser {
    /// For the choices of the user and the profiles.
    config: PathBuf,
    /// For what Riggy has to know only while the browser runs.
    cache: PathBuf,
    /// The command that calls [`watch`]; none in tests.
    watcher: Vec<OsString>,
    vpn: Arc<Routing>,
}

impl AgentsBrowser {
    /// `config` and `cache` are the desktop's folders for the files of programs. `watcher` is a command of Riggy that calls [`watch`].
    pub fn new(config: &Path, cache: &Path, watcher: Vec<OsString>) -> Self {
        let before = config.join(WINDOW);
        let (config, cache) = if before.is_dir() {
            (before, cache.join(WINDOW))
        } else {
            (
                config.join("riggy/agent-browser"),
                cache.join("riggy/agent-browser"),
            )
        };
        Self {
            config,
            cache,
            watcher,
            vpn: Arc::default(),
        }
    }

    pub fn with_vpns(mut self, vpns: Arc<Vpns>) -> Self {
        self.vpn = Arc::new(Routing::with_vpns(vpns));
        self
    }

    /// Starts it unless it runs, and returns the address of its DevTools, such as `ws://127.0.0.1:9333/devtools/browser/1234`.
    pub fn devtools_address(&self, settings: &BrowserSettings) -> Result<String, String> {
        self.started(settings, false)
    }

    pub fn devtools_for(
        &self,
        settings: &BrowserSettings,
        url: &str,
        requested: bool,
    ) -> Result<String, String> {
        let address = self.devtools_address(settings)?;
        self.once_started(|| self.vpn.check_read(&self.cache, &address, url, requested))?;
        Ok(address)
    }

    /// The browser answers a moment before its websites are noted down. Who starts it holds the lock until then, so a refusal counts only under the lock.
    fn once_started(&self, check: impl Fn() -> Result<(), String>) -> Result<(), String> {
        check().or_else(|_| {
            let _lock = self.locked().map_err(|err| err.to_string())?;
            check()
        })
    }

    fn started(&self, settings: &BrowserSettings, in_front: bool) -> Result<String, String> {
        let port = self.port()?;
        let usage = self.usage();
        usage.note();
        if usage.state() != State::Ending
            && let Some(address) = port.address()
        {
            return Ok(address);
        }
        // Somebody else may be starting or ending it.
        let _lock = self.locked().map_err(|err| err.to_string())?;
        if let Some(address) = port.address() {
            return Ok(address);
        }
        self.start(port, settings, in_front)
    }

    fn start(
        &self,
        port: Port,
        settings: &BrowserSettings,
        in_front: bool,
    ) -> Result<String, String> {
        let fault = |err: io::Error| err.to_string();
        let choices = self.chosen()?;
        let browser = choices.browser()?;
        let program = browser.program().ok_or("it is not installed")?;
        let profile = self.config.join(browser.key);
        let pages = choices
            .prepare(browser, &profile, settings.use_browser_mcp)
            .map_err(fault)?;
        // Where the user has to add the extensions, they should see it.
        let is_minimised = !in_front && pages.is_empty();
        let by_desktop = is_minimised
            && window::prepared(&self.cache, choices.hidden_from_taskbar, true, false).is_ok();
        let mut command = Command::new(program);
        command
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("--remote-debugging-port={}", port.0))
            .args([
                "--remote-debugging-address=127.0.0.1",
                "--no-first-run",
                "--no-default-browser-check",
                // Keeps the sign-ins without "stay signed in": Chromium drops their cookies at its end unless the next start brings back the last session. Vivaldi does so by default.
                "--restore-last-session",
            ])
            .arg(format!("--class={WINDOW}"))
            .args(pages)
            // Without it, GTK 3 finds no modules from the profiles of NixOS: Vivaldi 8.3 unloads GTK modules after the start, and KDE's colorreload-gtk-module leaves a file monitor behind whose callback then points into unmapped code. The next change of colors in Plasma crashed Vivaldi.
            .env_remove("GTK_PATH");
        let mut launch = self.vpn.prepare().map_err(fault)?;
        if let Some((launch, _)) = &launch {
            command.args(launch.arguments());
        }
        start_detached(&mut command).map_err(fault)?;
        let until = Instant::now() + START;
        let address = loop {
            if let Some(address) = port.address() {
                break address;
            }
            if Instant::now() >= until {
                let (name, port, start) = (browser.name, port.0, START.as_secs());
                return Err(format!(
                    "{name} did not open its port {port} within {start} seconds"
                ));
            }
            std::thread::sleep(LOOK);
        };
        if let Some((launch, _reservation)) = launch.as_mut() {
            // A browser started from somewhere else may have won the profile while we were starting.
            if !ending::has_arguments(&profile, &launch.arguments()) {
                return Err(riggy_domain::vpn::REOPEN_AGENT_BROWSER.into());
            }
            launch.browser.clone_from(&address);
            launch.write(&self.cache).map_err(fault)?;
        }
        if is_minimised {
            window::settled(port, &address, by_desktop);
        }
        self.usage().set(if is_minimised {
            State::Hidden
        } else {
            State::Shown
        });
        let watched = Watched {
            port: port.0,
            profile,
            cache: self.cache.clone(),
            left_over: port.open_pages().unwrap_or_default(),
        };
        if let Err(err) = watched.start(&self.watcher) {
            eprintln!("riggy: the agent browser will not end by itself: {err}");
        }
        Ok(address)
    }

    fn port(&self) -> Result<Port, String> {
        Ok(Port(self.chosen()?.port))
    }

    fn chosen(&self) -> Result<choosing::Choices, String> {
        choosing::Choices::read(&self.config)
    }

    fn usage(&self) -> Usage {
        Usage::new(&self.cache)
    }

    /// The lock under which the browser starts and ends, so that it never starts twice and nobody uses it while it closes.
    fn locked(&self) -> io::Result<File> {
        ending::locked(&self.cache)
    }
}

impl AgentBrowser for AgentsBrowser {
    fn keep_vpn(&self, settings: &VpnSettings) {
        self.vpn.keep(settings, &self.cache, || self.port().ok());
    }

    fn check_address(&self, url: &str) -> Result<(), String> {
        if let Some(address) = self.port()?.address() {
            self.once_started(|| self.vpn.check(&self.cache, &address, url))?;
        }
        Ok(())
    }

    fn while_marked(
        &self,
        settings: &BrowserSettings,
        work: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        let address = self.devtools_address(settings)?;
        let port = self.port()?;
        // Several agents may look for the browser at once, each with a page of its own.
        static NEXT_MARK: AtomicU64 = AtomicU64::new(1);
        let mark = NEXT_MARK.fetch_add(1, Ordering::Relaxed);
        // DevTools' own page, since Browser MCP does not see empty ones.
        let page = port.url(&format!("version?riggy={}-{mark}", std::process::id()));
        // Over the WebSocket and in the background: over HTTP, the browser would bring its window to the front.
        let tab = json!({ "url": page, "background": true });
        DevTools::over_socket(&address)?.call(None, "Target.createTarget", tab, PATIENCE)?;
        work(&page);
        // Not by the number it had at first: a browser that has just started may have given it another one. The user may have closed it already, or the whole browser.
        for target in port.pages().unwrap_or_default() {
            if target.url == page {
                let _ = port.close(&target);
            }
        }
        Ok(())
    }

    fn show(&self, settings: &BrowserSettings, url: Option<&str>) -> Result<(), String> {
        let address = self.started(settings, true)?;
        self.usage().set(State::Shown);
        let (choices, port) = (self.chosen()?, self.port()?);
        let url = url.map(completed);
        if let Some(url) = &url {
            self.once_started(|| self.vpn.check(&self.cache, &address, url))?;
        }
        let pages = port.pages().map_err(|err| err.to_string())?;
        let page = match (url, pages.into_iter().next()) {
            (None, Some(page)) => page,
            (url, _) => port
                .open(url.as_deref().unwrap_or("about:blank"))
                .map_err(|err| err.to_string())?,
        };
        if window::prepared(&self.cache, choices.hidden_from_taskbar, false, true).is_err() {
            window::set(&address, &page, "normal");
            port.activate(&page).map_err(|err| err.to_string())?;
        }
        Ok(())
    }

    fn choices(&self, settings: &BrowserSettings) -> Result<BrowserChoices, String> {
        let choices = self.chosen()?;
        Ok(BrowserChoices {
            browsers: choosing::installed(),
            extensions: choices.extensions(settings.use_browser_mcp),
            hidden_from_taskbar: window::can_be_hidden().then_some(choices.hidden_from_taskbar),
            browser: choices.browser,
        })
    }

    fn change(&self, _: &BrowserSettings, change: &BrowserChange) -> Result<(), String> {
        let mut choices = self.chosen()?;
        match change {
            BrowserChange::Use(key) => {
                let installed = choosing::installed();
                if key != NONE && !installed.iter().any(|browser| browser.key == *key) {
                    return Err(format!("{key} is not installed"));
                }
                choices.browser = Some(key.clone());
            }
            BrowserChange::Extension { key, on } => {
                let off: &mut BTreeSet<String> = &mut choices.extensions_off;
                if *on {
                    off.remove(key);
                } else {
                    off.insert(key.clone());
                }
            }
            BrowserChange::HideFromTaskbar(on) => {
                window::prepared(&self.cache, *on, false, false)
                    .map_err(|_| "the desktop cannot hide windows from the taskbar")?;
                choices.hidden_from_taskbar = *on;
            }
        }
        choices.write(&self.config).map_err(|err| err.to_string())
    }
}

/// An address as the user may write it, with its beginning.
fn completed(url: &str) -> String {
    if url.contains("://") || url.starts_with("about:") {
        url.into()
    } else if url.starts_with("localhost") || url.starts_with("127.") {
        format!("http://{url}")
    } else {
        format!("https://{url}")
    }
}

#[cfg(test)]
mod tests {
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
            let browser =
                AgentsBrowser::new(&folder.join("config"), &folder.join("cache"), Vec::new());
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
                        let Ok(request) = serde_json::from_slice::<Value>(&message.into_data())
                        else {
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
}
