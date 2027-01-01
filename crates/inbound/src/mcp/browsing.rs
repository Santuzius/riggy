//! Everything around web pages: reading, clicking and showing them, with Riggy's own tools or with those of agent-web-renderer and Browser MCP, which are passed on.

use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use riggy_domain::agent::{Page, PageReason};
use riggy_domain::agent_browser::NONE;
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, McpServer};
use riggy_domain::ports::{AgentBrowser, Hands, ToolProgram};
use riggy_domain::settings::BrowserSettings;
use riggy_services::reading::Reader;
use serde_json::{Value, json};

use super::passing::{Absence, PassedOn, Running};
use super::reading;
use super::tabs::{Tabs, own_tabs};
use super::using;
use super::{Agent, Effect, Present, Tools, annotations, codes, failed, language, text};

const PAGES: &str = include_str!("pages.md");
const READING: &str = include_str!("reading.md");
/// The same while agent-web-renderer reads the pages.
const RENDERED_PAGES: &str = include_str!("rendered_pages.md");
const RENDERING: &str = include_str!("rendering.md");
/// The tools of agent-web-renderer in whose place `read_page` comes.
const REPLACED: [&str; 8] = [
    "render_page",
    "render_pages",
    "link_urls",
    "find_careers",
    "ats_jobs",
    "geizhals_categories",
    "geizhals_list",
    "geizhals_product",
];
const CLICKING: &str = include_str!("clicking.md");
/// The same while Browser MCP clicks.
const PASSED_CLICKING: &str = include_str!("passed_clicking.md");
const SHOWING: &str = include_str!("showing.md");
/// How long an agent waits for tools that are not known yet. What is not there by then is announced later. Codex gives a server [10 seconds](https://learn.chatgpt.com/docs/extend/mcp) to start.
const LIST: Duration = Duration::from_secs(8);
/// How long a call goes on trying while a program still starts. The agent itself waits less at a time.
const START: Duration = Duration::from_secs(120);
/// How long a program may take to start for the first time, when it may load parts of itself from the net.
const LEARNING: Duration = Duration::from_secs(300);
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
/// How long Browser MCP may take to close a tab, when it still works through commands of the agent.
const CLOSING: Duration = Duration::from_secs(30);

/// Chooses a program by the settings.
type Choice = Box<dyn Fn(&BrowserSettings) -> Arc<dyn ToolProgram> + Send + Sync>;

/// Gives an agent hands of its own in the agent browser.
pub type NewHands = Box<dyn Fn() -> Arc<dyn Hands> + Send + Sync>;

/// The programs behind the tools of all agents.
pub struct Programs {
    /// agent-web-renderer, which reads pages where Riggy has no browser for it.
    renderer: Choice,
    /// Clicks in place of Riggy's own hands if the user wants it.
    browser_mcp: Choice,
    hands: Option<NewHands>,
    browser: Box<dyn AgentBrowser>,
    reader: Arc<Reader>,
    /// The renderer that runs as long as an agent is connected, and the settings that chose it.
    shared: Mutex<(BrowserSettings, Weak<PassedOn>)>,
    /// The settings for which [`Programs::learn`] was called last.
    learned: Mutex<Option<BrowserSettings>>,
}

impl Programs {
    pub fn new(
        renderer: Choice,
        browser_mcp: Choice,
        hands: Option<NewHands>,
        browser: Box<dyn AgentBrowser>,
        reader: Arc<Reader>,
    ) -> Self {
        Self {
            renderer,
            browser_mcp,
            hands,
            browser,
            reader,
            shared: Mutex::default(),
            learned: Mutex::default(),
        }
    }

    /// Starts each program once whose tools are not known yet, so that the first agent does not have to wait for them. Returns when they are known or cannot be learned.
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
        let has_own = self.own_hands(settings).is_some();
        let browser_mcp = (!has_own).then_some(&self.browser_mcp);
        let renderer = (!self.reader.is_ready()).then_some(&self.renderer);
        for choice in [renderer, browser_mcp].into_iter().flatten() {
            let program = choice(settings);
            if program.known_tools().is_none()
                && let Some(program) = installed(program)
            {
                program.start("Riggy");
                let _ = program.running(Instant::now() + LEARNING);
                program.end();
            }
        }
    }

    /// The one for all agents; none if Riggy reads itself or it is not installed.
    fn renderer(&self, settings: &BrowserSettings) -> Option<Arc<PassedOn>> {
        if self.reader.is_ready() {
            return None;
        }
        let mut shared = self.shared.lock().unwrap();
        if let Some(renderer) = shared.1.upgrade()
            && shared.0 == *settings
        {
            return Some(renderer);
        }
        let renderer = installed((self.renderer)(settings))?;
        *shared = (settings.clone(), Arc::downgrade(&renderer));
        Some(renderer)
    }

    /// None if Browser MCP clicks.
    fn own_hands(&self, settings: &BrowserSettings) -> Option<&NewHands> {
        self.hands.as_ref().filter(|_| !settings.use_browser_mcp)
    }

    fn behind(&self, settings: &BrowserSettings) -> Arc<Behind> {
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
            renderer: self.renderer(settings),
            browser_id: Mutex::default(),
        })
    }

    /// One more for a single agent, since it knows by its connection whose tabs are whose; none if it is not installed.
    fn browser_mcp(&self, settings: &BrowserSettings) -> Option<Arc<PassedOn>> {
        installed((self.browser_mcp)(settings))
    }
}

fn installed(program: Arc<dyn ToolProgram>) -> Option<Arc<PassedOn>> {
    program.is_installed().then(|| PassedOn::new(program))
}

/// What one agent uses; none if it is not installed.
struct Behind {
    /// Whether there is an agent browser.
    has_browser: bool,
    renderer: Option<Arc<PassedOn>>,
    browser_mcp: Option<Arc<PassedOn>>,
    hands: Option<Arc<dyn Hands>>,
    /// How Browser MCP calls the agent browser, once it is known. The user's own browser may have its extension too.
    browser_id: Mutex<Option<String>>,
}

impl Behind {
    fn programs(&self) -> impl Iterator<Item = &Arc<PassedOn>> {
        self.renderer.iter().chain(&self.browser_mcp)
    }

    fn is_browser_mcp(&self, program: &Arc<PassedOn>) -> bool {
        let browser_mcp = self.browser_mcp.as_ref();
        browser_mcp.is_some_and(|browser_mcp| Arc::ptr_eq(browser_mcp, program))
    }

    fn start(&self, agent: &str) {
        if let Some(renderer) = &self.renderer {
            renderer.start("Riggy");
        }
        if let Some(browser_mcp) = &self.browser_mcp {
            browser_mcp.start(agent);
        }
    }

    /// All tools as the agent gets them, and whether that may not be the last word. A program whose tools are not known yet gets until `until`.
    fn tools(&self, until: Instant) -> (Vec<Value>, bool) {
        let mut tools = Vec::new();
        let mut more_come = false;
        for program in self.programs() {
            let effect = if self.is_browser_mcp(program) {
                Effect::Anything
            } else {
                Effect::Nothing
            };
            let (list, may_change) = program.tools(until);
            more_come |= may_change;
            tools.extend(list.into_iter().map(|mut tool| {
                // What the program says itself counts.
                if tool["annotations"].is_null() {
                    tool["annotations"] = annotations(effect);
                }
                tool
            }));
        }
        (tools, more_come)
    }

    /// Closes the tabs the agent has opened. Browser MCP refuses it for all others, so pages of the user stay.
    fn close_tabs(&self) {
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
    fn end(&self) {
        if let Some(browser_mcp) = &self.browser_mcp {
            browser_mcp.end();
        }
    }
}

/// The addresses that commands for Browser MCP open.
fn opened(commands: &str) -> Vec<&str> {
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

    /// The tools behind this server and its own, and whether more may come.
    fn offered(&self, behind: &Behind, until: Instant) -> (Vec<Value>, bool) {
        let (mut tools, more_come) = behind.tools(until);
        if self.programs.reader.is_ready() {
            let is_replaced = |tool: &Value| REPLACED.iter().any(|name| tool["name"] == *name);
            tools.retain(|tool| !is_replaced(tool));
            tools.insert(0, reading::tool());
        }
        if behind.hands.is_some() {
            tools.push(using::tool());
        }
        if behind.has_browser {
            tools.push(show_page_tool(&(self.settings)().speech.languages));
        }
        (tools, more_come)
    }

    /// The result of a tool of another program; none if no program has it.
    fn passed_on(&self, behind: &Behind, tool: &str, arguments: &Value) -> Option<Value> {
        behind.start(&self.agent.caller().name);
        let until = Instant::now() + START;
        let mut missing = Vec::new();
        for program in behind.programs().filter(|program| program.may_have(tool)) {
            match program.running(until) {
                Ok(running) if running.has(tool) => {
                    let call = || {
                        running.call(tool, arguments).unwrap_or_else(|reason| {
                            failed(format!("{}: {reason}", program.name()))
                        })
                    };
                    return Some(if behind.is_browser_mcp(program) {
                        self.tabs
                            .used(|| match self.reach_browser(behind, &running) {
                                Ok(()) => call(),
                                Err(reason) => failed(reason),
                            })
                    } else {
                        call()
                    });
                }
                Ok(_) => {}
                Err(Absence::StillStarting) => {
                    missing.push(format!("{} still starts", program.name()));
                }
                Err(Absence::Failed(reason)) => {
                    missing.push(format!("{} does not run: {reason}", program.name()));
                }
            }
        }
        (!missing.is_empty()).then(|| {
            failed(format!(
                "There is no tool {tool} at the moment. {}.",
                missing.join(". ")
            ))
        })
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

    fn show_page(&self, arguments: &Value) -> Value {
        let page = match page(arguments, &(self.settings)().speech.languages) {
            Ok(page) => page,
            Err(reason) => return failed(format!("{reason} The page is not open.")),
        };
        let needs_user = page.reason.needs_user();
        let answer = self.agent.events.shows(&self.agent.caller(), page);
        let told = match answer {
            Ok(Answer::Delivered) => "The page is open and the user has been told.".to_owned(),
            Ok(Answer::NotDelivered(_)) => {
                "The page is open, but the user has not been told. Tell them in your message."
                    .to_owned()
            }
            Err(reason) => {
                return failed(format!(
                    "The page is not open: {reason}. Give the user its address in your message."
                ));
            }
        };
        text(if needs_user {
            format!("{told} End your turn now and go on when the user says that they are done.")
        } else {
            told
        })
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
        instructions(
            self.programs.reader.is_ready(),
            behind.renderer.is_some(),
            behind.has_browser,
            match (&behind.hands, &behind.browser_mcp) {
                (Some(_), _) => Some(CLICKING),
                (None, Some(_)) => Some(PASSED_CLICKING),
                (None, None) => None,
            },
        )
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
        for program in behind.programs() {
            let _ = program.running(until);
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
            let settings = (self.settings)();
            Some(reading::read(&self.programs.reader, &settings, arguments))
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

/// What Browser MCP answers to `commands`, or why it does not do them.
fn answer(browser_mcp: &Running, commands: &str) -> Result<String, String> {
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
fn browser_of<'a, 'b>(tab: &str, known: &'a [Browser<'b>]) -> Option<&'a Browser<'b>> {
    let (_, rest) = tab.trim_start_matches(['*', ' ']).split_once(' ')?;
    if rest.starts_with('[') {
        let is_named = |browser: &&Browser| rest.starts_with(&format!("[{}] ", browser.label));
        return known.iter().find(is_named);
    }
    let mut ready = known.iter().filter(|browser| browser.state == Reach::Ready);
    ready.next().filter(|_| ready.next().is_none())
}

/// A line of the answer to `browser list`, such as `* b1 "Chrome" — 4 tabs`.
struct Browser<'a> {
    id: &'a str,
    label: String,
    state: Reach,
}

#[derive(PartialEq)]
enum Reach {
    Ready,
    /// The user has to allow it first.
    Waiting,
    Gone,
}

fn browsers(list: &str) -> impl Iterator<Item = Browser<'_>> {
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

/// What the agent is told to do with the tools there are; none if there are none. `clicking` is about the tool that clicks.
fn instructions(
    has_reader: bool,
    has_renderer: bool,
    has_browser: bool,
    clicking: Option<&'static str>,
) -> Option<String> {
    let only_rendered = has_renderer && !has_reader;
    let clicks = clicking.is_some();
    let parts = [
        (has_reader && has_browser && clicks, PAGES),
        (only_rendered && has_browser && clicks, RENDERED_PAGES),
        (has_reader, READING),
        (only_rendered, RENDERING),
        (clicks, clicking.unwrap_or_default()),
        (has_browser, SHOWING),
    ];
    let wanted: Vec<&str> = parts
        .into_iter()
        .filter_map(|(is_there, text)| is_there.then_some(text))
        .collect();
    (!wanted.is_empty()).then(|| wanted.join("\n"))
}

/// The help of `riggy mcp browser`, with the instructions for all its tools.
pub fn help() -> String {
    format!(
        "riggy mcp browser: MCP server (stdio) for web pages. Its tool `read_page(address, find?, part?, as?, pages?, anew?)` reads a page as text or as pictures, `browser(commands)` clicks and types in the agent browser, and `show_page(url, reason, text, language)` shows a page to the user. Tools whose program is not installed are left out.\n\nUsage: riggy mcp browser [--help]\n\n# Instructions for the agent\n\n{}",
        instructions(true, false, true, Some(CLICKING)).unwrap_or_default()
    )
}

fn show_page_tool(languages: &[Language]) -> Value {
    json!({
        "name": "show_page",
        "description": "Open a page in the agent browser for the user and tell them why. Only if you cannot go on without them, or if they asked to see it.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "Address of the page, with http:// or https://." },
                "reason": { "type": "string", "enum": PageReason::ALL.map(PageReason::name), "description": "sign_in: the user has to sign in. check: the page wants a proof that a human is there. result: the user asked for this page." },
                "text": { "type": "string", "description": "One short sentence for the user, which is read aloud: what the page is and what to do there. No Markdown, no address." },
                "language": { "type": "string", "enum": codes(languages), "description": "Language of the text." },
            },
            "required": ["url", "reason", "text", "language"],
        },
        "annotations": annotations(Effect::Pages),
    })
}

/// The page in the arguments of the tool, or what is wrong with them.
fn page(arguments: &Value, languages: &[Language]) -> Result<Page, String> {
    let argument = |name: &str| arguments[name].as_str().unwrap_or_default().trim();
    let url = argument("url");
    let is_web = ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    // Local files and the browser's own pages are nothing an agent should open for the user.
    if !is_web || url.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err(format!("Error: {url:?} is no address of a web page."));
    }
    let text = argument("text");
    if text.is_empty() {
        return Err("Error: the text is empty.".into());
    }
    Ok(Page {
        url: url.into(),
        reason: argument("reason")
            .parse()
            .map_err(|err| format!("Error: {err}."))?,
        text: text.into(),
        language: language(arguments, languages)?,
    })
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use riggy_domain::agent::AgentId;
    use riggy_domain::agent_browser::{BrowserChange, BrowserChoices};
    use riggy_domain::clicking::{Course, Gain, Step};
    use riggy_domain::ports::{Pipes, WebPages};
    use riggy_domain::reading::{Loaded, Manners, Pictures, Visit};
    use riggy_domain::settings::Settings;

    use super::super::fakes::{FakeEvents, SEEN_AT_FIRST};
    use super::super::{Changes, serve};
    use super::*;

    /// A program with these tools. What a call returns depends on the tool:
    /// `slow` waits for a call of `fast`, unless there was one before, `end` ends the program, `browser` needs a browser, everything else returns its arguments.
    struct FakeProgram {
        tools: &'static [&'static str],
        is_installed: bool,
        starts: AtomicUsize,
        agent_browser: FakeBrowser,
        /// What `browser` was asked to do, without the questions.
        commands: Arc<Mutex<Vec<String>>>,
        /// The tools it had when it ran last.
        known: Mutex<Option<Vec<Value>>>,
        /// It starts once this is free.
        held: Mutex<()>,
    }

    impl FakeProgram {
        fn new(tools: &'static [&'static str]) -> Self {
            Self {
                tools,
                is_installed: true,
                starts: AtomicUsize::new(0),
                agent_browser: FakeBrowser::default(),
                commands: Arc::default(),
                known: Mutex::default(),
                held: Mutex::default(),
            }
        }
    }

    impl ToolProgram for FakeProgram {
        fn name(&self) -> &str {
            "Fake"
        }

        fn is_installed(&self) -> bool {
            self.is_installed
        }

        fn start(&self) -> Result<Pipes, String> {
            self.starts.fetch_add(1, Ordering::Relaxed);
            drop(self.held.lock().unwrap());
            let (requests, input) = std::io::pipe().unwrap();
            let (output, mut answers) = std::io::pipe().unwrap();
            let (tools, agent_browser) = (self.tools, self.agent_browser.clone());
            let commands = self.commands.clone();
            std::thread::spawn(move || {
                let mut held_back = None;
                let mut was_fast = false;
                for line in BufReader::new(requests).lines().map_while(Result::ok) {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let id = &request["id"];
                    let result = match request["method"].as_str().unwrap() {
                        "initialize" => json!({}),
                        "tools/list" => {
                            json!({ "tools": tools.iter().map(|tool| json!({ "name": tool })).collect::<Vec<_>>() })
                        }
                        "tools/call" => match request["params"]["name"].as_str().unwrap() {
                            "slow" if !was_fast => {
                                held_back = Some(id.clone());
                                continue;
                            }
                            "slow" => text("late"),
                            "end" => return,
                            "browser" => {
                                let wanted = &request["params"]["arguments"]["commands"];
                                match wanted.as_str().unwrap() {
                                    "tab list" => text(agent_browser.tabs()),
                                    "browser list" => text(agent_browser.list()),
                                    other => {
                                        commands.lock().unwrap().push(other.into());
                                        text(request["params"]["arguments"].to_string())
                                    }
                                }
                            }
                            _ => text(request["params"]["arguments"].to_string()),
                        },
                        _ => continue,
                    };
                    writeln!(answers, "Not every line is an answer").unwrap();
                    writeln!(answers, "{}", json!({ "id": id, "result": result })).unwrap();
                    if request["params"]["name"] == "fast" {
                        was_fast = true;
                        if let Some(id) = held_back.take() {
                            let late = json!({ "id": id, "result": text("late") });
                            writeln!(answers, "{late}").unwrap();
                        }
                    }
                }
            });
            Ok(Pipes {
                input: Box::new(input),
                output: Box::new(BufReader::new(output)),
            })
        }

        fn known_tools(&self) -> Option<Vec<Value>> {
            self.known.lock().unwrap().clone()
        }

        fn keep_tools(&self, tools: &[Value]) {
            *self.known.lock().unwrap() = Some(tools.to_vec());
        }
    }

    fn named(name: &str) -> Value {
        json!({ "name": name })
    }

    /// Is there for the program once it has been started. The user's own browser always is, and was used last.
    #[derive(Clone, Default)]
    struct FakeBrowser {
        /// How often it was looked for.
        searches: Arc<AtomicUsize>,
        is_marked: Arc<AtomicBool>,
        is_missing: bool,
    }

    impl FakeBrowser {
        fn list(&self) -> String {
            let own = "* b1 \"Chrome\" — 1 tab";
            match self.searches.load(Ordering::Relaxed) {
                0 => own.into(),
                _ => format!("{own}\n  b2 \"Chrome 2\" — 3 tabs"),
            }
        }

        fn tabs(&self) -> String {
            let tabs = "* 5 [Chrome 2] \"\" — https://example.org (yours)\n  6 [Chrome] \"\" — https://example.com";
            if self.is_marked.load(Ordering::Relaxed) {
                format!("{tabs}\n  7 [Chrome 2] \"\" — http://mark")
            } else {
                tabs.into()
            }
        }
    }

    impl AgentBrowser for FakeBrowser {
        fn while_marked(
            &self,
            _: &BrowserSettings,
            work: &mut dyn FnMut(&str),
        ) -> Result<(), String> {
            self.searches.fetch_add(1, Ordering::Relaxed);
            self.is_marked.store(true, Ordering::Relaxed);
            work("http://mark");
            self.is_marked.store(false, Ordering::Relaxed);
            Ok(())
        }

        fn choices(&self, _: &BrowserSettings) -> Result<BrowserChoices, String> {
            Ok(BrowserChoices {
                browser: Some(if self.is_missing { NONE } else { "vivaldi" }.into()),
                ..BrowserChoices::default()
            })
        }

        fn change(&self, _: &BrowserSettings, _: &BrowserChange) -> Result<(), String> {
            unreachable!("only the user does this")
        }

        fn show(&self, _: &BrowserSettings, _: Option<&str>) -> Result<(), String> {
            unreachable!("the core shows pages")
        }
    }

    fn programs(renderer: &Arc<FakeProgram>, browser_mcp: &Arc<FakeProgram>) -> Programs {
        let (renderer, browser_mcp) = (renderer.clone(), browser_mcp.clone());
        let browser = Box::new(browser_mcp.agent_browser.clone());
        Programs::new(
            Box::new(move |_| renderer.clone()),
            Box::new(move |_| browser_mcp.clone()),
            None,
            browser,
            Arc::new(Reader::new(Box::new(Web(false)), String::new())),
        )
    }

    /// The web, if there is a browser for it.
    struct Web(bool);

    impl WebPages for Web {
        fn is_ready(&self) -> bool {
            self.0
        }

        fn manners(&self, _: &str) -> Manners {
            Manners::default()
        }

        fn load(&self, visit: &Visit) -> Result<Loaded, String> {
            Err(format!("{} is not there", visit.address))
        }

        fn pictures(&self, _: &Visit) -> Result<Pictures, String> {
            unreachable!("nobody asks for them")
        }
    }

    #[test]
    fn reading_comes_in_place_of_rendering_if_there_is_a_browser_for_it() {
        let renderer = Arc::new(FakeProgram::new(&["render_page", "geizhals_list"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let events = FakeEvents::default();
        let mut programs = programs(&renderer, &browser_mcp);
        programs.reader = Arc::new(Reader::new(Box::new(Web(true)), String::new()));
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let browsing = Browsing::new(agent, &Settings::default, &programs);
        let (tools, _) = browsing.tools();
        let names: Vec<_> = tools.iter().map(|tool| &tool["name"]).collect();
        assert_eq!(names, ["read_page", "browser", "show_page"]);
        assert!(!browsing.instructions().unwrap().contains("render_page"));
        assert_eq!(renderer.starts.load(Ordering::Relaxed), 0);
        let answer = browsing.call("read_page", &json!({ "address": "https://a.org" }));
        let answer = answer.unwrap()["content"][0]["text"].to_string();
        assert!(answer.contains("is not there"), "{answer}");
    }

    /// The replies to `lines` in the order in which they come.
    fn conversation(
        renderer: &Arc<FakeProgram>,
        browser_mcp: &Arc<FakeProgram>,
        lines: &[Value],
    ) -> Vec<Value> {
        let events = FakeEvents::default();
        let programs = programs(renderer, browser_mcp);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let browsing = Browsing::new(agent, &Settings::default, &programs);
        let greeting = json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "clientInfo": { "name": "codex" } } });
        let lines: Vec<Value> = std::iter::once(greeting)
            .chain(lines.iter().cloned())
            .collect();
        let replies = super::super::fakes::conversation(&lines, false, |input, output| {
            serve(&browsing, &Changes::default(), input, output).unwrap();
        });
        assert_eq!(browsing.agent.caller().name, "Codex");
        replies
    }

    fn call(id: u32, tool: &str, arguments: Value) -> Value {
        json!({ "id": id, "method": "tools/call", "params": { "name": tool, "arguments": arguments } })
    }

    fn reply(replies: &[Value], id: u32) -> &Value {
        replies.iter().find(|reply| reply["id"] == id).unwrap()
    }

    fn told(replies: &[Value], id: u32) -> &str {
        reply(replies, id)["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
    }

    #[test]
    fn the_addresses_in_commands_are_found() {
        let commands =
            "tab new https://a.org/b\nclick e12\n  goto \"c.org\"\ntab new\nfind \"goto d\"";
        assert_eq!(opened(commands), ["https://a.org/b", "c.org"]);
    }

    #[test]
    fn the_tools_of_both_programs_and_its_own_are_offered() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let list = json!({ "id": 1, "method": "tools/list" });
        let names = |replies: &[Value]| -> Vec<String> {
            let tools = reply(replies, 1)["result"]["tools"].as_array().unwrap();
            tools
                .iter()
                .map(|tool| tool["name"].as_str().unwrap().to_owned())
                .collect()
        };
        let replies = conversation(&renderer, &browser_mcp, std::slice::from_ref(&list));
        assert_eq!(names(&replies), ["render_page", "browser", "show_page"]);
        let hints = |hint: &str| {
            let tools = &reply(&replies, 1)["result"]["tools"];
            [0, 1, 2].map(|tool| tools[tool]["annotations"][hint] == true)
        };
        assert_eq!(hints("readOnlyHint"), [true, false, false]);
        assert_eq!(hints("destructiveHint"), [false, true, false]);

        let missing = Arc::new(FakeProgram {
            is_installed: false,
            ..FakeProgram::new(&["render_page"])
        });
        let mut without = FakeProgram::new(&["browser"]);
        without.agent_browser.is_missing = true;
        let replies = conversation(&missing, &Arc::new(without), &[list]);
        assert_eq!(names(&replies), ["browser"]);
        assert_eq!(replies[0]["result"]["instructions"], PASSED_CLICKING);
        assert_eq!(missing.starts.load(Ordering::Relaxed), 0);
        assert_eq!(instructions(false, false, false, None), None);
        assert!(PAGES.trim_end().chars().count() <= SEEN_AT_FIRST);
        assert!(
            instructions(true, false, true, Some(CLICKING))
                .unwrap()
                .starts_with(PAGES)
        );
    }

    #[test]
    fn known_tools_are_offered_while_the_programs_still_start() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser", "new"]));
        renderer.keep_tools(&[named("render_page")]);
        browser_mcp.keep_tools(&[named("browser")]);
        let events = FakeEvents::default();
        let programs = programs(&renderer, &browser_mcp);
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let browsing = Browsing::new(agent, &Settings::default, &programs);
        let names = |tools: &[Value]| -> Vec<String> {
            let name = |tool: &Value| tool["name"].as_str().unwrap().to_owned();
            tools.iter().map(name).collect()
        };
        let held = [&renderer, &browser_mcp].map(|program| program.held.lock().unwrap());
        let (told, more_come) = browsing.tools();
        assert_eq!(names(&told), ["render_page", "browser", "show_page"]);
        assert_eq!(told[1]["annotations"]["destructiveHint"], true);
        assert!(more_come);
        // Without waiting for either of them.
        assert_eq!(browsing.call("nowhere", &Value::Null), None);
        drop(held);
        // One of them was updated meanwhile.
        assert!(browsing.all_there(&told));
        let (told, more_come) = browsing.tools();
        assert_eq!(names(&told), ["render_page", "browser", "new", "show_page"]);
        assert!(!more_come && !browsing.all_there(&told));
        assert_eq!(browser_mcp.known_tools().unwrap().len(), 2);
    }

    #[test]
    fn tools_are_learned_once() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        renderer.keep_tools(&[named("render_page")]);
        let programs = programs(&renderer, &browser_mcp);
        for _ in 0..2 {
            programs.learn(&BrowserSettings::default());
        }
        assert_eq!(browser_mcp.known_tools().unwrap(), [named("browser")]);
        let starts = [&renderer, &browser_mcp].map(|it| it.starts.load(Ordering::Relaxed));
        assert_eq!(starts, [0, 1]);
    }

    /// Hands that do nothing but note when their tabs close.
    #[derive(Default)]
    struct FakeHands {
        steps: AtomicUsize,
        closings: AtomicUsize,
    }

    impl Hands for FakeHands {
        fn perform(&self, _: &BrowserSettings, steps: &[Step]) -> Course {
            self.steps.fetch_add(steps.len(), Ordering::Relaxed);
            Course {
                gains: steps.iter().map(|_| Ok(Gain::Nothing)).collect(),
                ..Course::default()
            }
        }

        fn close(&self) {
            self.closings.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn riggys_own_hands_click_unless_the_user_wants_browser_mcp() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let hands = Arc::new(FakeHands::default());
        let mut programs = programs(&renderer, &browser_mcp);
        let own = hands.clone();
        programs.hands = Some(Box::new(move || own.clone()));
        programs.learn(&BrowserSettings::default());
        let events = FakeEvents::default();
        let agent = || Agent::new(&events, AgentId(1), Vec::new());
        let browsing = Browsing::new(agent(), &Settings::default, &programs);
        let arguments = json!({ "commands": "goto example.org\nclick e1" });
        let result = browsing.call("browser", &arguments).unwrap();
        assert_eq!(result["content"][0]["text"], "✓ 2 steps");
        let wrong = browsing.call("browser", &json!({ "commands": "jump" }));
        assert_eq!(wrong.unwrap()["isError"], true);
        assert_eq!(hands.steps.load(Ordering::Relaxed), 2);
        browsing.leave();
        assert_eq!(hands.closings.load(Ordering::Relaxed), 1);
        assert_eq!(browser_mcp.starts.load(Ordering::Relaxed), 0);

        let settings = || {
            let mut settings = Settings::default();
            settings.browser.use_browser_mcp = true;
            settings
        };
        let browsing = Browsing::new(agent(), &settings, &programs);
        let result = browsing.call("browser", &arguments).unwrap();
        assert_ne!(result["content"][0]["text"], "✓ 2 steps");
        assert_eq!(hands.steps.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn a_slow_call_holds_no_other_up() {
        let renderer = Arc::new(FakeProgram::new(&["slow", "fast"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["other"]));
        // The program itself holds "slow" back until "fast" comes, so one after the other this would never end.
        let replies = conversation(
            &renderer,
            &browser_mcp,
            &[
                call(1, "slow", json!({})),
                call(2, "other", json!({ "b": 2 })),
                call(3, "nowhere", json!({})),
            ]
            .into_iter()
            .chain((4..8).map(|id| call(id, "fast", json!({ "a": id }))))
            .collect::<Vec<_>>(),
        );
        assert_eq!(told(&replies, 1), "late");
        assert_eq!(told(&replies, 2), r#"{"b":2}"#);
        assert_eq!(told(&replies, 7), r#"{"a":7}"#);
        assert_eq!(
            reply(&replies, 3)["error"]["message"],
            "Unknown tool: nowhere"
        );
        assert_eq!(renderer.starts.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn all_agents_share_the_reader_and_each_has_its_own_browser_mcp() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let events = FakeEvents::default();
        let programs = programs(&renderer, &browser_mcp);
        let connected = |id| {
            let agent = Agent::new(&events, AgentId(id), Vec::new());
            let browsing = Browsing::new(agent, &Settings::default, &programs);
            // Not always the last word, since the tools are known after the first time.
            let (tools, _) = browsing.tools();
            assert!(tools.len() == 3 && !browsing.all_there(&tools));
            browsing
        };
        let starts = || [&renderer, &browser_mcp].map(|it| it.starts.load(Ordering::Relaxed));
        let (first, second) = (connected(1), connected(2));
        assert_eq!(starts(), [1, 2]);
        first.leave();
        drop(first);
        // The other one is not disturbed.
        let read = |agent: &Browsing| agent.call("render_page", &json!(1));
        assert_eq!(read(&second), Some(text("1")));
        second.leave();
        let used = second.call("browser", &json!({ "commands": "goto" }));
        assert_eq!(used.unwrap()["isError"], true);
        drop(second);
        assert_eq!(starts(), [1, 2]);
        // With the last agent the reader has ended.
        assert_eq!(read(&connected(3)), Some(text("1")));
        assert_eq!(starts(), [2, 3]);
    }

    #[test]
    fn switched_off_nothing_runs_behind_it() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let events = FakeEvents::default();
        let programs = programs(&renderer, &browser_mcp);
        let is_on = AtomicBool::new(false);
        let settings = || {
            let mut settings = Settings::default();
            settings.servers.browsing = is_on.load(Ordering::Relaxed);
            settings
        };
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let browsing = Browsing::new(agent, &settings, &programs);
        let starts = || [&renderer, &browser_mcp].map(|it| it.starts.load(Ordering::Relaxed));
        assert_eq!(browsing.tools(), (Vec::new(), false));
        assert_eq!(browsing.instructions(), None);
        let read = || browsing.call("render_page", &json!(1)).unwrap();
        assert_eq!(read()["isError"], true);
        assert_eq!(starts(), [0, 0]);
        assert!(!browsing.adapt());

        is_on.store(true, Ordering::Relaxed);
        assert!(browsing.adapt());
        assert_eq!(browsing.tools().0.len(), 3);
        assert_eq!(read(), text("1"));
        browsing.call("browser", &json!({ "commands": "goto" }));
        is_on.store(false, Ordering::Relaxed);
        assert!(browsing.adapt());
        // The agent's tab is closed, and nobody holds the reader any more.
        let commands = browser_mcp.commands.lock().unwrap();
        assert_eq!(commands.last().unwrap(), "tab close 5");
        assert!(programs.shared.lock().unwrap().1.upgrade().is_none());
        assert_eq!(read()["isError"], true);
        assert_eq!(starts(), [1, 1]);
    }

    #[test]
    fn a_program_that_has_ended_starts_again() {
        let program = PassedOn::new(Arc::new(FakeProgram::new(&["end", "echo"])));
        let running = || {
            program.start("Codex");
            let running = program.running(Instant::now() + START);
            running.ok().expect("the program runs")
        };
        let first = running();
        assert_eq!(
            first.call("end", &Value::Null).unwrap_err(),
            "It has ended without an answer"
        );
        assert_eq!(running().call("echo", &json!(1)).unwrap(), text("1"));
    }

    #[test]
    fn agents_use_their_own_browser_and_not_the_users() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let commands = json!({ "commands": "goto" });
        for _ in 0..2 {
            let replies = conversation(
                &renderer,
                &browser_mcp,
                &[
                    call(1, "browser", commands.clone()),
                    call(2, "browser", commands.clone()),
                ],
            );
            assert_eq!(told(&replies, 1), commands.to_string());
        }
        // Once per agent.
        let searches = &browser_mcp.agent_browser.searches;
        assert_eq!(searches.load(Ordering::Relaxed), 2);
        // The agent's tab closes when it leaves.
        let turn = ["browser use b2", "goto", "goto", "tab close 5"];
        assert_eq!(*browser_mcp.commands.lock().unwrap(), turn.repeat(2));
    }

    #[test]
    fn a_tab_tells_its_browser() {
        let list = "* b1 \"My \\\"own\\\"\" — waiting for Allow in its popup\n  b2 \"Work\" — 2 tabs\n  b3 \"Chrome\" — disconnected";
        let known: Vec<_> = browsers(list).collect();
        let id = |tab: &str, known: &[Browser]| browser_of(tab, known).map(|b| b.id.to_owned());
        assert_eq!(known.len(), 3);
        assert_eq!(known[0].label, "My \"own\"");
        assert!(known[0].state == Reach::Waiting && known[2].state == Reach::Gone);
        // With one browser that is ready its tabs do not name it.
        assert_eq!(id("  7 \"[Chrome] \" — about:blank", &known).unwrap(), "b2");
        assert_eq!(id("* 7 [Chrome] \"\" — about:blank", &known).unwrap(), "b3");
        let both: Vec<_> = browsers("  b1 \"A\" — 1 tab\n  b2 \"B\" — 1 tab").collect();
        assert_eq!(id("  7 \"\" — about:blank", &both), None);
    }

    #[test]
    fn a_page_is_shown_and_the_agent_learns_what_to_do() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let show = |id, url: &str, reason: &str| {
            call(
                id,
                "show_page",
                json!({ "url": url, "reason": reason, "text": "Please sign in.", "language": "en" }),
            )
        };
        let replies = conversation(
            &renderer,
            &browser_mcp,
            &[
                show(1, "https://example.org", "sign_in"),
                show(2, "HTTPS://example.org", "result"),
                show(3, "https://broken.org", "result"),
                show(4, "file:///etc/passwd", "result"),
                show(5, "https://example.org", "fun"),
            ],
        );
        assert_eq!(
            told(&replies, 1),
            "The page is open and the user has been told. End your turn now and go on when the user says that they are done."
        );
        assert_eq!(
            told(&replies, 2),
            "The page is open and the user has been told."
        );
        assert!(told(&replies, 3).starts_with("The page is not open: no."));
        assert!(told(&replies, 4).contains("no address of a web page"));
        assert!(told(&replies, 5).contains("unknown reason \"fun\""));
        for (id, is_error) in [(1, false), (2, false), (3, true), (4, true), (5, true)] {
            let result = &reply(&replies, id)["result"];
            assert_eq!(result["isError"] == true, is_error, "{id}");
        }
    }
}
