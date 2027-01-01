//! The browser for the agents, which agent-web-renderer finds, starts and brings to the front: an installed one with a profile of its own.

use std::io;
use std::net::TcpStream;
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use riggy_domain::agent_browser::{BrowserChange, BrowserChoices};
use riggy_domain::ports::AgentBrowser;
use riggy_domain::settings::BrowserSettings;
use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::HandshakeError;

use crate::processes::tools::command;

/// How long the browser may take to open or close a tab.
const DEVTOOLS: Duration = Duration::from_secs(10);

pub struct RenderersBrowser;

/// Starts the agent browser unless it runs, and returns the address of its DevTools.
pub fn devtools_address(settings: &BrowserSettings) -> Result<String, String> {
    let printed = run(settings, &[])?;
    let address = websocket(&printed).map(Into::into);
    address.ok_or_else(|| "agent-web-renderer names no address".into())
}

impl AgentBrowser for RenderersBrowser {
    fn while_marked(
        &self,
        settings: &BrowserSettings,
        work: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        // Whether it runs already is agent-web-renderer's business, so there is never a second one, whoever starts it.
        let started = run(settings, &[])?;
        let devtools = devtools(&started).ok_or("agent-web-renderer names no address")?;
        // Several agents may look for the browser at once, each with a page of its own.
        static NEXT_MARK: AtomicU64 = AtomicU64::new(1);
        let mark = NEXT_MARK.fetch_add(1, Ordering::Relaxed);
        // DevTools' own page, since Browser MCP does not see empty ones.
        let address = format!("{devtools}/version?riggy={}-{mark}", std::process::id());
        let tab = Tab::opened(&started, &devtools, &address)?;
        work(&address);
        drop(tab);
        Ok(())
    }

    fn show(&self, settings: &BrowserSettings, url: Option<&str>) -> Result<(), String> {
        let arguments: Vec<_> = std::iter::once("show").chain(url).collect();
        run(settings, &arguments).map(drop)
    }

    fn choices(&self, settings: &BrowserSettings) -> Result<BrowserChoices, String> {
        serde_json::from_str(&run(settings, &["settings"])?).map_err(|err| err.to_string())
    }

    fn change(&self, settings: &BrowserSettings, change: &BrowserChange) -> Result<(), String> {
        let arguments = match change {
            BrowserChange::Use(key) => vec!["use", key],
            BrowserChange::Extension { key, on } => {
                vec!["extensions", if *on { "on" } else { "off" }, key]
            }
            BrowserChange::HideFromTaskbar(on) => {
                vec!["taskbar", if *on { "hide" } else { "show" }]
            }
        };
        run(settings, &arguments).map(drop)
    }
}

/// What `agent-web-renderer browser` with `arguments` prints.
fn run(settings: &BrowserSettings, arguments: &[&str]) -> Result<String, String> {
    let output = command(&settings.renderer_with("browser"))?
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| err.to_string())?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into())
    } else {
        Err(reason(&String::from_utf8_lossy(&output.stderr)))
    }
}

/// The address of the browser's DevTools over HTTP, from the one that agent-web-renderer prints, such as `ws://127.0.0.1:9333/devtools/browser/1234`.
fn devtools(printed: &str) -> Option<String> {
    let (host, _) = websocket(printed)?.strip_prefix("ws://")?.split_once('/')?;
    Some(format!("http://{host}/json"))
}

/// The address in what agent-web-renderer prints: the last line.
fn websocket(printed: &str) -> Option<&str> {
    printed.trim().lines().last()
}

/// A tab that closes when it is dropped.
struct Tab<'a> {
    devtools: &'a str,
    address: &'a str,
}

/// A tab as DevTools describe it.
#[derive(Deserialize)]
struct Target {
    id: String,
    url: String,
}

impl<'a> Tab<'a> {
    /// Opens it in the background, for which DevTools have to be asked over the WebSocket address that agent-web-renderer `printed`: over HTTP, the browser would bring its window to the front.
    fn opened(printed: &str, devtools: &'a str, address: &'a str) -> Result<Self, String> {
        let request = json!({
            "id": 1,
            "method": "Target.createTarget",
            "params": {"url": address, "background": true},
        });
        let reply = asked(printed, &request).map_err(|err| err.to_string())?;
        match reply.get("error") {
            Some(error) => Err(format!("the browser opens no tab: {error}")),
            None => Ok(Self { devtools, address }),
        }
    }

    fn close(&self) -> Result<(), ureq::Error> {
        let targets: Vec<Target> = agent()
            .get(format!("{}/list", self.devtools))
            .call()?
            .body_mut()
            .read_json()?;
        // Not by the number it had at first: a browser that has just started may have given it another one.
        for target in targets.iter().filter(|target| target.url == self.address) {
            agent()
                .get(format!("{}/close/{}", self.devtools, target.id))
                .call()?;
        }
        Ok(())
    }
}

impl Drop for Tab<'_> {
    fn drop(&mut self) {
        // The user may have closed it already, or the whole browser.
        let _ = self.close();
    }
}

/// The browser's reply to `request`, over the WebSocket address that agent-web-renderer `printed`.
fn asked(printed: &str, request: &Value) -> Result<Value, tungstenite::Error> {
    let url = websocket(printed).unwrap_or_default();
    let host = url.trim_start_matches("ws://").split('/').next();
    let stream = TcpStream::connect(host.unwrap_or_default())?;
    stream.set_read_timeout(Some(DEVTOOLS))?;
    stream.set_write_timeout(Some(DEVTOOLS))?;
    let (mut socket, _) = tungstenite::client(url, stream).map_err(|err| match err {
        HandshakeError::Failure(err) => err,
        HandshakeError::Interrupted(_) => io::Error::from(io::ErrorKind::TimedOut).into(),
    })?;
    socket.send(request.to_string().into())?;
    loop {
        // Events may come before the reply.
        let message = socket.read()?;
        let reply: Value = serde_json::from_slice(&message.into_data()).unwrap_or_default();
        if reply["id"] == request["id"] {
            return Ok(reply);
        }
    }
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(DEVTOOLS))
        // It runs on this computer.
        .proxy(None)
        .build()
        .into()
}

/// The last line of its complaint, without its name.
fn reason(complaint: &str) -> String {
    let line = complaint.trim().lines().last();
    line.unwrap_or("agent-web-renderer gives no reason")
        .trim_start_matches("agent-web-renderer: ")
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reason_is_the_last_line_without_the_name() {
        let complaint = "Something else\nagent-web-renderer: no browser is installed\n";
        assert_eq!(reason(complaint), "no browser is installed");
        assert_eq!(reason(""), "agent-web-renderer gives no reason");
    }

    #[test]
    fn a_failure_is_told_and_a_missing_program_too() {
        let with = |renderer: &[&str]| BrowserSettings {
            renderer: renderer.iter().map(|&word| word.into()).collect(),
            ..BrowserSettings::default()
        };
        // The shell gets "browser", "show" and the address as arguments of the script.
        let script = r#"test "$*" = "show https://example.org" || { echo "$*" >&2; exit 1; }"#;
        let shell = with(&["sh", "-c", script]);
        let shown = RenderersBrowser.show(&shell, Some("https://example.org"));
        assert_eq!(shown, Ok(()));
        assert_eq!(RenderersBrowser.show(&shell, None), Err("show".to_owned()));
        let missing = with(&["riggy-has-no-such-program"]);
        assert!(RenderersBrowser.choices(&missing).is_err());
        let unused = &mut |_: &str| unreachable!("there is no browser");
        assert!(RenderersBrowser.while_marked(&missing, unused).is_err());
    }

    #[test]
    fn its_choices_are_read_and_changed() {
        let printed = r#"{"browsers": [{"key": "edge", "name": "Microsoft Edge"}], "browser": null, "extensions": [{"key": "a", "name": "A", "purpose": "helps", "on": true}], "hidden_from_taskbar": null}"#;
        let script = format!(
            "case \"$*\" in settings) echo '{printed}';; 'extensions off a') ;; *) exit 1;; esac"
        );
        let shell = BrowserSettings {
            renderer: ["sh", "-c", &script].map(String::from).into(),
            ..BrowserSettings::default()
        };
        let choices = RenderersBrowser.choices(&shell).unwrap();
        assert_eq!(choices.in_use(), Some("edge"));
        assert_eq!(choices.extensions[0].purpose, "helps");
        assert_eq!(choices.hidden_from_taskbar, None);
        let off = BrowserChange::Extension {
            key: "a".into(),
            on: false,
        };
        assert_eq!(RenderersBrowser.change(&shell, &off), Ok(()));
        let hide = BrowserChange::HideFromTaskbar(true);
        assert!(RenderersBrowser.change(&shell, &hide).is_err());
    }

    #[test]
    fn the_browser_is_asked_over_its_websocket() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let printed = format!(
            "Started\nws://{}/devtools/browser/1\n",
            listener.local_addr().unwrap()
        );
        let browser = std::thread::spawn(move || {
            let mut socket = tungstenite::accept(listener.accept().unwrap().0).unwrap();
            let request: Value =
                serde_json::from_slice(&socket.read().unwrap().into_data()).unwrap();
            for reply in [r#"{"method": "event"}"#, r#"{"id": 1, "result": {}}"#] {
                socket.send(reply.into()).unwrap();
            }
            request
        });
        let tab = Tab::opened(&printed, "", "http://a");
        assert!(tab.is_ok());
        // Nothing to close here.
        std::mem::forget(tab);
        let request = browser.join().unwrap();
        assert_eq!(request["method"], "Target.createTarget");
        assert_eq!(request["params"]["background"], true);
        assert!(Tab::opened("vivaldi", "", "http://a").is_err());
    }

    #[test]
    fn devtools_answer_where_the_browser_says() {
        let printed = "ws://127.0.0.1:9333/devtools/browser/1234\n";
        assert_eq!(devtools(printed).unwrap(), "http://127.0.0.1:9333/json");
        assert_eq!(devtools("vivaldi"), None);
    }
}
