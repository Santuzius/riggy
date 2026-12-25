//! The browser for the agents, which agent-web-renderer finds, starts and brings to the front: an installed one with a profile of its own.

use std::process::Stdio;
use std::time::Duration;

use riggy_domain::agent_browser::{BrowserChange, BrowserChoices};
use riggy_domain::ports::AgentBrowser;
use riggy_domain::settings::BrowserSettings;
use serde::Deserialize;

use crate::processes::tools::command;

/// How long the browser may take to open or close a tab.
const DEVTOOLS: Duration = Duration::from_secs(10);

pub struct RenderersBrowser;

impl AgentBrowser for RenderersBrowser {
    fn while_marked(
        &self,
        settings: &BrowserSettings,
        work: &mut dyn FnMut(&str),
    ) -> Result<(), String> {
        // Whether it runs already is agent-web-renderer's business, so there is never a second one, whoever starts it.
        let started = run(settings, &[])?;
        let devtools = devtools(&started).ok_or("agent-web-renderer names no address")?;
        // DevTools' own page, since Browser MCP does not see empty ones.
        let address = format!("{devtools}/version?riggy={}", std::process::id());
        let tab = Tab::opened(&devtools, &address).map_err(|err| err.to_string())?;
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
    let (host, _) = printed
        .trim()
        .lines()
        .last()?
        .strip_prefix("ws://")?
        .split_once('/')?;
    Some(format!("http://{host}/json"))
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
    fn opened(devtools: &'a str, address: &'a str) -> Result<Self, ureq::Error> {
        agent()
            .put(format!("{devtools}/new?{address}"))
            .send_empty()?;
        Ok(Self { devtools, address })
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
    fn devtools_answer_where_the_browser_says() {
        let printed = "ws://127.0.0.1:9333/devtools/browser/1234\n";
        assert_eq!(devtools(printed).unwrap(), "http://127.0.0.1:9333/json");
        assert_eq!(devtools("vivaldi"), None);
    }
}
