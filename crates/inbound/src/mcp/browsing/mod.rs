//! Everything around web pages: reading, clicking and showing them, with Riggy's own tools, or with that of Browser MCP, which is passed on.

mod connecting;
mod programs;
mod showing;
#[cfg(test)]
mod tests;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::messages::McpServer;
use serde_json::Value;

use super::tabs::Tabs;
use super::{Agent, Present, Tools, failed, reading, using};
use programs::{Behind, opened};
use showing::show_page_tool;

pub use programs::{NewHands, Programs};

const PAGES: &str = include_str!("../instructions/pages.md");
const READING: &str = include_str!("../instructions/reading.md");
const CLICKING: &str = include_str!("../instructions/clicking.md");
/// The same while Browser MCP clicks.
const PASSED_CLICKING: &str = include_str!("../instructions/passed_clicking.md");
const SHOWING: &str = include_str!("../instructions/showing.md");
/// How long an agent waits for tools that are not known yet. What is not there by then is announced later. Codex gives a server [10 seconds](https://learn.chatgpt.com/docs/extend/mcp) to start.
const LIST: Duration = Duration::from_secs(8);

pub struct Browsing<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    programs: &'a Programs,
    /// None while the user has switched this server off.
    behind: Mutex<Option<Arc<Behind>>>,
    tabs: Tabs,
}

impl<'a> Browsing<'a> {
    pub fn new(agent: Agent<'a>, settings: &'a Present<'a>, programs: &'a Programs) -> Self {
        let present = settings();
        let behind = present
            .servers
            .browsing
            .then(|| programs.behind(&present.browser));
        Self {
            agent,
            settings,
            programs,
            behind: Mutex::new(behind),
            tabs: Tabs::default(),
        }
    }

    fn behind(&self) -> Option<Arc<Behind>> {
        self.behind.lock().unwrap().clone()
    }

    /// All tools, and whether more may come.
    fn offered(&self, behind: &Behind, until: Instant) -> (Vec<Value>, bool) {
        let (mut tools, more_come) = behind.tools(until);
        tools.insert(0, reading::tool());
        if behind.hands.is_some() {
            tools.push(using::tool());
        }
        if behind.has_browser {
            tools.push(show_page_tool(&(self.settings)().speech.languages));
        }
        (tools, more_come)
    }
}

impl Tools for Browsing<'_> {
    const NAME: &'static str = McpServer::Browsing.name();
    const TITLE: &'static str = "Riggy's browser";
    /// Some pages take minutes.
    const SIDE_BY_SIDE: bool = true;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        let behind = self.behind()?;
        Some(instructions(
            behind.has_browser,
            match (&behind.hands, &behind.browser_mcp) {
                (Some(_), _) => Some(CLICKING),
                (None, Some(_)) => Some(PASSED_CLICKING),
                (None, None) => None,
            },
        ))
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let Some(behind) = self.behind() else {
            return (Vec::new(), false);
        };
        behind.start(&self.agent.caller().name);
        self.offered(&behind, Instant::now() + LIST)
    }

    fn all_there(&self, told: &[Value]) -> bool {
        let Some(behind) = self.behind() else {
            // The agent hears of it from the settings.
            return false;
        };
        // Starting ends by itself, one way or the other.
        let until = Instant::now() + Duration::from_secs(3600);
        if let Some(browser_mcp) = &behind.browser_mcp {
            let _ = browser_mcp.running(until);
        }
        self.offered(&behind, Instant::now()).0 != told
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        let Some(behind) = self.behind() else {
            return Some(failed(
                "The user has switched off the tools for web pages in Riggy's settings, so do not try again.",
            ));
        };
        if tool == reading::NAME {
            Some(reading::read(
                &self.programs.reader,
                self.settings,
                arguments,
            ))
        } else if tool == "show_page" && behind.has_browser {
            Some(self.show_page(arguments))
        } else {
            let opened = opened(arguments["commands"].as_str().unwrap_or_default());
            let reader = &self.programs.reader;
            if let Err(reason) = reader.wait_for_turn(&opened, &(self.settings)()) {
                return Some(failed(reason));
            }
            match &behind.hands {
                Some(hands) if tool == using::NAME => {
                    let settings = (self.settings)();
                    let call = || using::use_pages(hands.as_ref(), &settings, arguments);
                    Some(self.tabs.used(call))
                }
                _ => self.passed_on(&behind, tool, arguments),
            }
        }
    }

    /// Closes the agent's tabs whenever it no longer needs them.
    fn look_after(&self) {
        let last_said = || self.agent.events.last_said(&self.agent.caller());
        self.tabs.tidy_up(last_said, || {
            if let Some(behind) = self.behind() {
                behind.close_tabs();
            }
        });
    }

    /// Switched off, it closes the agent's tabs and lets go of the programs.
    fn adapt(&self) -> bool {
        let settings = (self.settings)();
        let mut present = self.behind.lock().unwrap();
        if settings.servers.browsing == present.is_some() {
            return false;
        }
        let before = present.take();
        if settings.servers.browsing {
            *present = Some(self.programs.behind(&settings.browser));
        }
        drop(present);
        if let Some(behind) = before {
            self.tabs.close(|| behind.close_tabs());
            behind.end();
        }
        true
    }

    /// Returns when the agent's tabs are closed.
    fn leave(&self) {
        self.agent.leave();
        let behind = self.behind();
        self.tabs.leave(|| {
            if let Some(behind) = &behind {
                behind.close_tabs();
            }
        });
        if let Some(behind) = behind {
            behind.end();
        }
    }
}

/// What the agent is told to do with the tools there are. `clicking` is about the tool that clicks.
fn instructions(has_browser: bool, clicking: Option<&'static str>) -> String {
    let parts = [
        (has_browser && clicking.is_some(), PAGES),
        (true, READING),
        (clicking.is_some(), clicking.unwrap_or_default()),
        (has_browser, SHOWING),
    ];
    let wanted: Vec<&str> = parts
        .into_iter()
        .filter_map(|(is_there, text)| is_there.then_some(text))
        .collect();
    wanted.join("\n")
}

/// The help of `riggy mcp browser`, with the instructions for all its tools.
pub fn help() -> String {
    format!(
        "riggy mcp browser: MCP server (stdio) for web pages. Its tool `read_page(address, find?, part?, as?, pages?, anew?)` reads a page as text or as pictures, `browser(commands)` clicks and types in the agent browser, and `show_page(url, reason, text, language)` shows a page to the user. Tools whose program is not installed are left out.\n\nUsage: riggy mcp browser [--help]\n\n# Instructions for the agent\n\n{}",
        instructions(true, Some(CLICKING))
    )
}
