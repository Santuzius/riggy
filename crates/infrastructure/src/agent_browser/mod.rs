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
mod tests;
