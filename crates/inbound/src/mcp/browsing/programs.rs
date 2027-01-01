//! The programs that can work in the agent browser, and what belongs to one agent there.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::agent_browser::NONE;
use riggy_domain::ports::{AgentBrowser, Hands, ToolProgram};
use riggy_domain::settings::BrowserSettings;
use riggy_services::reading::Reader;
use serde_json::{Value, json};

use crate::mcp::passing::PassedOn;
use crate::mcp::tabs::own_tabs;
use crate::mcp::{Effect, annotations};

/// How long a program may take to start for the first time, when it may load parts of itself from the net.
const LEARNING: Duration = Duration::from_secs(300);
/// How long Browser MCP may take to close a tab, when it still works through commands of the agent.
const CLOSING: Duration = Duration::from_secs(30);
/// Chooses a program by the settings.
type Choice = Box<dyn Fn(&BrowserSettings) -> Arc<dyn ToolProgram> + Send + Sync>;
/// Gives an agent hands of its own in the agent browser.
pub type NewHands = Box<dyn Fn() -> Arc<dyn Hands> + Send + Sync>;

/// The programs behind the tools of all agents.
pub struct Programs {
    /// Clicks in place of Riggy's own hands if the user wants it.
    pub(super) browser_mcp: Choice,
    pub(super) hands: Option<NewHands>,
    pub(super) browser: Box<dyn AgentBrowser>,
    pub(super) reader: Arc<Reader>,
    /// The settings for which [`Programs::learn`] was called last.
    learned: Mutex<Option<BrowserSettings>>,
}

impl Programs {
    pub fn new(
        browser_mcp: Choice,
        hands: Option<NewHands>,
        browser: Box<dyn AgentBrowser>,
        reader: Arc<Reader>,
    ) -> Self {
        Self {
            browser_mcp,
            hands,
            browser,
            reader,
            learned: Mutex::default(),
        }
    }

    /// Starts Browser MCP once if it clicks and its tools are not known yet, so that the first agent does not have to wait for them. Returns when they are known or cannot be learned.
    pub fn learn(&self, settings: &BrowserSettings) {
        if self
            .learned
            .lock()
            .unwrap()
            .replace(settings.clone())
            .as_ref()
            == Some(settings)
        {
            return;
        }
        if self.own_hands(settings).is_some() {
            return;
        }
        let program = (self.browser_mcp)(settings);
        if program.known_tools().is_none()
            && let Some(program) = installed(program)
        {
            program.start("Riggy");
            let _ = program.running(Instant::now() + LEARNING);
            program.end();
        }
    }

    /// None if Browser MCP clicks.
    fn own_hands(&self, settings: &BrowserSettings) -> Option<&NewHands> {
        self.hands.as_ref().filter(|_| !settings.use_browser_mcp)
    }

    pub(super) fn behind(&self, settings: &BrowserSettings) -> Arc<Behind> {
        let own = self.own_hands(settings);
        let choices = self.browser.choices(settings).unwrap_or_default();
        let has_browser = choices.in_use().is_some_and(|key| key != NONE);
        Arc::new(Behind {
            has_browser,
            browser_mcp: match own {
                Some(_) => None,
                None => self.browser_mcp(settings),
            },
            hands: own.filter(|_| has_browser).map(|new| new()),
            browser_id: Mutex::default(),
        })
    }

    /// One more for a single agent, since it knows by its connection whose tabs are whose; none if it is not installed.
    pub(super) fn browser_mcp(&self, settings: &BrowserSettings) -> Option<Arc<PassedOn>> {
        installed((self.browser_mcp)(settings))
    }
}

fn installed(program: Arc<dyn ToolProgram>) -> Option<Arc<PassedOn>> {
    program.is_installed().then(|| PassedOn::new(program))
}

/// What one agent uses.
pub(super) struct Behind {
    /// Whether there is an agent browser.
    pub(super) has_browser: bool,
    /// None if Riggy clicks itself or it is not installed.
    pub(super) browser_mcp: Option<Arc<PassedOn>>,
    pub(super) hands: Option<Arc<dyn Hands>>,
    /// How Browser MCP calls the agent browser, once it is known. The user's own browser may have its extension too.
    pub(super) browser_id: Mutex<Option<String>>,
}

impl Behind {
    pub(super) fn start(&self, agent: &str) {
        if let Some(browser_mcp) = &self.browser_mcp {
            browser_mcp.start(agent);
        }
    }

    /// The tools of Browser MCP as the agent gets them, and whether that may not be the last word. If they are not known yet, it gets until `until`.
    pub(super) fn tools(&self, until: Instant) -> (Vec<Value>, bool) {
        let Some(browser_mcp) = &self.browser_mcp else {
            return (Vec::new(), false);
        };
        let (mut tools, may_change) = browser_mcp.tools(until);
        for tool in &mut tools {
            // What the program says itself counts.
            if tool["annotations"].is_null() {
                tool["annotations"] = annotations(Effect::Anything);
            }
        }
        (tools, may_change)
    }

    /// Closes the tabs the agent has opened. Browser MCP refuses it for all others, so pages of the user stay.
    pub(super) fn close_tabs(&self) {
        if let Some(hands) = &self.hands {
            hands.close();
        }
        let program = self.browser_mcp.as_ref();
        let Some(Ok(running)) = program.map(|program| program.running(Instant::now())) else {
            return;
        };
        let answer = |commands: String| {
            running.call_within(Some(CLOSING), "browser", &json!({ "commands": commands }))
        };
        let Ok(list) = answer("tab list".into()) else {
            return;
        };
        let list = list["content"][0]["text"].as_str().unwrap_or_default();
        for tab in own_tabs(list) {
            let _ = answer(format!("tab close {tab}"));
        }
    }

    /// Ends what only this agent has used.
    pub(super) fn end(&self) {
        if let Some(browser_mcp) = &self.browser_mcp {
            browser_mcp.end();
        }
    }
}

/// The addresses that commands for Browser MCP open.
pub(super) fn opened(commands: &str) -> Vec<&str> {
    let lines = commands.lines().map(str::trim);
    let addresses = lines.filter_map(|line| {
        let address = line
            .strip_prefix("goto ")
            .or_else(|| line.strip_prefix("open "))
            .or_else(|| line.strip_prefix("tab new "))?;
        Some(address.trim().trim_matches(['"', '\'']))
    });
    addresses.filter(|address| !address.is_empty()).collect()
}
