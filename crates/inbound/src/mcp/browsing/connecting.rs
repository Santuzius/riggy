//! Calls for Browser MCP, and how it finds the agent browser.

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::Browsing;
use super::programs::{Behind, opened};
use crate::mcp::failed;
use crate::mcp::passing::{Absence, Running};

/// How long a call goes on trying while a program still starts. The agent itself waits less at a time.
pub(super) const START: Duration = Duration::from_secs(120);
/// How long the extension of a browser that was just started may take to connect.
const CONNECTING: Duration = Duration::from_secs(20);
/// How long to wait for that before a browser that asks for the user's permission counts as the agents' one.
const PERMITTED: Duration = Duration::from_secs(5);
/// How often to look whether it has connected.
const LOOK: Duration = Duration::from_millis(300);
/// How long a browser that has just connected gets before its first use. New tabs of Vivaldi cannot be used at first.
const SETTLED: Duration = Duration::from_secs(1);
/// How long Browser MCP may take to say which browsers and tabs there are.
const LISTING: Duration = Duration::from_secs(15);
/// How the answer of Browser MCP begins while no browser is connected.
const NO_BROWSER: &str = "No browser is connected";

impl<'a> Browsing<'a> {
    /// The result of a tool of Browser MCP; none if it has no such tool.
    pub(super) fn passed_on(
        &self,
        behind: &Behind,
        tool: &str,
        arguments: &Value,
    ) -> Option<Value> {
        let browser_mcp = behind.browser_mcp.as_ref()?;
        if !browser_mcp.may_have(tool) {
            return None;
        }
        let name = browser_mcp.name();
        behind.start(&self.agent.caller().name);
        let missing = match browser_mcp.running(Instant::now() + START) {
            Ok(running) => {
                return running.has(tool).then(|| {
                    self.tabs.used(|| {
                        match self.reach_browser(behind, &running).and_then(|()| {
                            if behind.has_browser {
                                for address in
                                    opened(arguments["commands"].as_str().unwrap_or_default())
                                {
                                    self.programs.browser.check_address(address)?;
                                }
                            }
                            Ok(())
                        }) {
                            Ok(()) => running
                                .call(tool, arguments)
                                .unwrap_or_else(|reason| failed(format!("{name}: {reason}"))),
                            Err(reason) => failed(reason),
                        }
                    })
                });
            }
            Err(Absence::StillStarting) => format!("{name} still starts"),
            Err(Absence::Failed(reason)) => format!("{name} does not run: {reason}"),
        };
        Some(failed(format!(
            "There is no tool {tool} at the moment. {missing}."
        )))
    }

    /// Sees to it that the agent's new tabs open in the agent browser, which is started if needed. Without this Browser MCP would take the browser the user has looked at last.
    fn reach_browser(&self, behind: &Behind, browser_mcp: &Running) -> Result<(), String> {
        if !behind.has_browser {
            return Ok(());
        }
        let mut known = behind.browser_id.lock().unwrap();
        let ask = |commands: &str| answer(browser_mcp, commands);
        if let Some(id) = known.as_deref()
            && let Ok(list) = ask("browser list")
            && browsers(&list).any(|browser| browser.id == id && browser.state == Reach::Ready)
        {
            return Ok(());
        }
        *known = None;
        // The page that only this browser has tells which one it is.
        let mut found = Err(String::new());
        let settings = (self.settings)().browser;
        self.programs
            .browser
            .while_marked(&settings, &mut |mark| found = found_browser(&ask, mark))
            .map_err(|reason| format!("The agent browser does not start: {reason}"))?;
        if let Some(id) = found? {
            ask(&format!("browser use {id}"))?;
            *known = Some(id);
        }
        Ok(())
    }
}

/// What Browser MCP answers to `commands`, or why it does not do them.
pub(super) fn answer(browser_mcp: &Running, commands: &str) -> Result<String, String> {
    let arguments = json!({ "commands": commands });
    let result = browser_mcp.call_within(Some(LISTING), "browser", &arguments)?;
    let text = result["content"][0]["text"].as_str().unwrap_or_default();
    if result["isError"] == true {
        Err(text.into())
    } else {
        Ok(text.into())
    }
}

/// How Browser MCP calls the browser with a page at the address `mark`. None if it can use no browser at all: then it says itself what the user has to do.
fn found_browser(
    ask: &impl Fn(&str) -> Result<String, String>,
    mark: &str,
) -> Result<Option<String>, String> {
    let since = Instant::now();
    let mut was_away = false;
    loop {
        // The browsers after the tabs, so that the one with the tab is among them.
        let tabs = ask("tab list").unwrap_or_default();
        let list = ask("browser list");
        let known: Vec<_> = list.iter().flat_map(|list| browsers(list)).collect();
        if let Some(browser) = tabs
            .lines()
            .find(|line| line.contains(mark))
            .and_then(|tab| browser_of(tab, &known))
        {
            if was_away {
                std::thread::sleep(SETTLED);
            }
            return Ok(Some(browser.id.into()));
        }
        was_away = true;
        if since.elapsed() >= PERMITTED {
            let mut waiting = known
                .iter()
                .filter(|browser| browser.state == Reach::Waiting);
            match (&list, waiting.next(), waiting.next()) {
                (Err(reason), ..) if !reason.starts_with(NO_BROWSER) => return Ok(None),
                (_, Some(only), None) => return Ok(Some(only.id.into())),
                _ => {}
            }
        }
        if since.elapsed() >= CONNECTING {
            return Err("The agent browser runs, but its extension Browser MCP does not answer. Ask the user to open the agent browser, to see whether the extension is installed and switched on, and to click its icon.".into());
        }
        std::thread::sleep(LOOK);
    }
}

/// The browser of a tab, from its line in the answer to `tab list`, which names it only if there are several: `12 [Chrome 2] "Title" — https://example.org`.
pub(super) fn browser_of<'a, 'b>(tab: &str, known: &'a [Browser<'b>]) -> Option<&'a Browser<'b>> {
    let (_, rest) = tab.trim_start_matches(['*', ' ']).split_once(' ')?;
    if rest.starts_with('[') {
        let is_named = |browser: &&Browser| rest.starts_with(&format!("[{}] ", browser.label));
        return known.iter().find(is_named);
    }
    let mut ready = known.iter().filter(|browser| browser.state == Reach::Ready);
    ready.next().filter(|_| ready.next().is_none())
}

/// A line of the answer to `browser list`, such as `* b1 "Chrome" — 4 tabs`.
pub(super) struct Browser<'a> {
    pub(super) id: &'a str,
    pub(super) label: String,
    pub(super) state: Reach,
}

#[derive(PartialEq)]
pub(super) enum Reach {
    Ready,
    /// The user has to allow it first.
    Waiting,
    Gone,
}

pub(super) fn browsers(list: &str) -> impl Iterator<Item = Browser<'_>> {
    list.lines().filter_map(|line| {
        let (id, rest) = line.trim_start_matches(['*', ' ']).split_once(' ')?;
        let (label, state) = rest.rsplit_once(" — ")?;
        Some(Browser {
            id,
            label: serde_json::from_str(label).ok()?,
            state: match state {
                "disconnected" => Reach::Gone,
                state if state.starts_with("waiting") => Reach::Waiting,
                _ => Reach::Ready,
            },
        })
    })
}
