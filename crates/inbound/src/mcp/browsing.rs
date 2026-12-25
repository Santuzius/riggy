//! Everything around web pages: the tools of agent-web-renderer and Browser MCP, which are passed on, and `show_page`.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::agent::{Page, PageReason, ReadPage, ReadingPlace, Said};
use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Client, Event, Request};
use riggy_domain::ports::{AgentBrowser, LinkClosed, ToolProgram};
use serde_json::{Value, json};

use super::passing::{Absence, PassedOn, Running};
use super::tabs::{OwnTab, Tabs, own_tabs};
use super::{Connect, Core, Present, Tools, codes, failed, language, text};

const READING: &str = include_str!("reading.md");
const CLICKING: &str = include_str!("clicking.md");
const SHOWING: &str = include_str!("showing.md");
/// How long an agent waits for the list of tools. What is not there by then is announced later.
const LIST: Duration = Duration::from_secs(20);
/// How long a call waits for a program that still starts.
const START: Duration = Duration::from_secs(120);
/// How long the core may take to open a page, with the start of the browser.
const OPENING: Duration = Duration::from_secs(40);
/// How long the extension of a browser that was just started may take to connect.
const CONNECTING: Duration = Duration::from_secs(20);
/// How long the core may take to say what the agent has said.
const ASKING: Duration = Duration::from_secs(5);
/// How long Browser MCP may take for a command of Riggy, when it still works through those of the agent.
const ONE_COMMAND: Duration = Duration::from_secs(30);
/// Where agent-web-renderer names the pages it has opened for a call, in the metadata of the result: a list of objects with `url`, `title` and `browser` (`agent` or `headless`).
const PAGES: &str = "agent-web-renderer/pages";
/// How the answer of Browser MCP begins while there is no browser for it. Nothing has been done then.
const NO_BROWSER: &str = "No browser is connected";

/// The programs behind the tools.
pub struct Programs {
    /// agent-web-renderer, which reads pages and starts the agent browser.
    pub renderer: Arc<dyn ToolProgram>,
    pub browser_mcp: Arc<dyn ToolProgram>,
    pub browser: Box<dyn AgentBrowser>,
}

pub struct Browsing<'a> {
    settings: &'a Present<'a>,
    core: Mutex<Core<'a>>,
    agent: Mutex<String>,
    /// None if they are not installed.
    renderer: Option<Arc<PassedOn>>,
    browser_mcp: Option<Arc<PassedOn>>,
    tabs: Tabs,
    browser: Box<dyn AgentBrowser>,
    news: Sender<News>,
    news_to_report: Mutex<Receiver<News>>,
}

/// What the agent has just done with web pages.
enum News {
    /// agent-web-renderer has opened these for it.
    Read(Vec<ReadPage>),
    /// It has used its tabs, which may show other pages now. These were in them only in between.
    UsedTabs(Vec<ReadPage>),
}

impl<'a> Browsing<'a> {
    pub fn new(connect: &'a Connect<'a>, settings: &'a Present<'a>, programs: Programs) -> Self {
        let installed =
            |program: Arc<dyn ToolProgram>| program.is_installed().then(|| PassedOn::new(program));
        let (news, news_to_report) = mpsc::channel();
        Self {
            settings,
            core: Mutex::new(Core::new(connect)),
            agent: Mutex::new("Agent".into()),
            renderer: installed(programs.renderer),
            browser_mcp: installed(programs.browser_mcp),
            tabs: Tabs::default(),
            browser: programs.browser,
            news,
            news_to_report: Mutex::new(news_to_report),
        }
    }

    /// Tells the core which pages the agent has opened, for as long as this runs. The agent does not wait for it.
    pub fn report(&self) {
        self.report_all(self.news_to_report.lock().unwrap().iter());
    }

    fn report_all(&self, news: impl Iterator<Item = News>) {
        let mut known = Vec::new();
        for news in news {
            let pages = match news {
                News::Read(pages) => pages,
                News::UsedTabs(mut pages) => {
                    let Some((_, tabs)) = self.own_tabs() else {
                        continue;
                    };
                    let is_new = |tab: &&OwnTab| is_web(&tab.url) && !known.contains(*tab);
                    pages.extend(
                        tabs.iter()
                            .filter(is_new)
                            .map(|tab| read_in_tab(&tab.url, &tab.title)),
                    );
                    known = tabs;
                    pages
                }
            };
            if !pages.is_empty() {
                let client = Client::Browser(self.agent.lock().unwrap().clone());
                // Without a core nobody wants to know.
                let _ = (self.core.lock().unwrap()).tell(&client, &Request::HasRead(pages));
            }
        }
    }

    /// Closes the agent's tabs whenever it no longer needs them, until it leaves.
    pub fn tidy_up(&self) {
        self.tabs.tidy_up(|| self.last_said(), || self.close_tabs());
    }

    /// The agent is gone. Returns when its tabs are closed.
    pub fn leave(&self) {
        self.tabs.leave(|| self.close_tabs());
    }

    /// None if the core does not run or knows nothing of the agent.
    fn last_said(&self) -> Option<Said> {
        let client = Client::Browser(self.agent.lock().unwrap().clone());
        let wanted = |event| match event {
            Event::LastSaid(said) => Some(said),
            _ => None,
        };
        self.core
            .lock()
            .unwrap()
            .answer(&client, &Request::LastSaid, ASKING, wanted)
            .ok()?
    }

    /// Closes the tabs the agent has opened. Browser MCP refuses it for all others, so pages of the user stay.
    fn close_tabs(&self) {
        if let Some((browser_mcp, tabs)) = self.own_tabs() {
            for tab in tabs {
                let _ = command(&browser_mcp, &format!("tab close {}", tab.number));
            }
        }
    }

    /// The tabs the agent has opened, and Browser MCP, which knows them; none if it does not run.
    fn own_tabs(&self) -> Option<(Arc<Running>, Vec<OwnTab>)> {
        let running = self.browser_mcp.as_ref()?.running(Instant::now()).ok()?;
        let list = command(&running, "tab list").ok()?;
        let tabs = own_tabs(list["content"][0]["text"].as_str().unwrap_or_default());
        Some((running, tabs))
    }

    /// The programs that are installed.
    fn programs(&self) -> impl Iterator<Item = &Arc<PassedOn>> {
        self.renderer.iter().chain(&self.browser_mcp)
    }

    fn start_programs(&self) {
        let agent = self.agent.lock().unwrap().clone();
        for program in self.programs() {
            program.start(&agent);
        }
    }

    /// The result of a tool of another program; none if no program has it.
    fn passed_on(&self, tool: &str, arguments: &Value) -> Option<Value> {
        self.start_programs();
        let until = Instant::now() + START;
        let mut missing = Vec::new();
        for program in self.programs() {
            match program.running(until) {
                Ok(running) if running.has(tool) => {
                    let call = || {
                        running.call(tool, arguments).unwrap_or_else(|reason| {
                            failed(format!("{}: {reason}", program.name()))
                        })
                    };
                    let is_browser_mcp = self
                        .browser_mcp
                        .as_ref()
                        .is_some_and(|browser_mcp| Arc::ptr_eq(browser_mcp, program));
                    let (result, news) = if is_browser_mcp {
                        let result = self.tabs.used(|| self.with_browser(call));
                        let pages = pages_between(arguments, &result);
                        (result, News::UsedTabs(pages))
                    } else {
                        let mut result = call();
                        let pages = pages_in(&mut result);
                        (result, News::Read(pages))
                    };
                    let _ = self.news.send(news);
                    return Some(result);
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

    /// The result of `call`, for which the agent browser is started if there is none.
    fn with_browser(&self, call: impl Fn() -> Value) -> Value {
        let mut result = call();
        if self.renderer.is_none() || !lacks_browser(&result) {
            return result;
        }
        if let Err(reason) = self.browser.start(&(self.settings)().browser) {
            return failed(format!("The agent browser does not start: {reason}"));
        }
        let until = Instant::now() + CONNECTING;
        while lacks_browser(&result) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(500));
            result = call();
        }
        result
    }

    fn show_page(&self, arguments: &Value) -> Value {
        let page = match page(arguments, &(self.settings)().speech.languages) {
            Ok(page) => page,
            Err(reason) => return failed(format!("{reason} The page is not open.")),
        };
        let needs_user = page.reason.needs_user();
        let client = Client::Browser(self.agent.lock().unwrap().clone());
        let answer =
            self.core
                .lock()
                .unwrap()
                .answer(
                    &client,
                    &Request::ShowPage(page),
                    OPENING,
                    |event| match event {
                        Event::PageShown(answer) => Some(Ok(answer)),
                        Event::Trouble(reason) => Some(Err(reason)),
                        _ => None,
                    },
                );
        let told = match answer {
            Ok(Ok(Answer::Speaking)) => "The page is open and the user has been told.".to_owned(),
            Ok(Ok(Answer::Silent(reason))) => format!(
                "The page is open, but nothing was spoken: {reason} Tell the user in your message."
            ),
            Ok(Err(reason)) | Err(LinkClosed(reason)) => {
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
    const NAME: &'static str = "riggy-browser";
    const TITLE: &'static str = "Riggy's browser";
    /// Some pages take minutes.
    const SIDE_BY_SIDE: bool = true;

    fn meet(&self, agent: &str) {
        *self.agent.lock().unwrap() = agent.into();
    }

    fn instructions(&self) -> Option<String> {
        instructions(self.renderer.is_some(), self.browser_mcp.is_some())
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        self.start_programs();
        let until = Instant::now() + LIST;
        let mut tools = Vec::new();
        let mut more_come = false;
        for program in self.programs() {
            match program.running(until) {
                Ok(running) => tools.extend(running.tools.iter().cloned()),
                Err(Absence::StillStarting) => more_come = true,
                Err(Absence::Failed(_)) => {}
            }
        }
        if self.renderer.is_some() {
            tools.push(show_page_tool(&(self.settings)().speech.languages));
        }
        (tools, more_come)
    }

    fn all_there(&self) -> bool {
        // Starting ends by itself, one way or the other.
        let until = Instant::now() + Duration::from_secs(3600);
        self.programs()
            .filter(|program| program.running(until).is_ok())
            .count()
            > 0
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        if tool == "show_page" && self.renderer.is_some() {
            Some(self.show_page(arguments))
        } else {
            self.passed_on(tool, arguments)
        }
    }
}

fn command(browser_mcp: &Running, command: &str) -> Result<Value, String> {
    browser_mcp.call_within(
        Some(ONE_COMMAND),
        "browser",
        &json!({ "commands": command }),
    )
}

fn read_in_tab(url: &str, title: &str) -> ReadPage {
    ReadPage {
        url: url.into(),
        title: title.into(),
        place: ReadingPlace::AgentBrowser,
    }
}

/// The pages that one call of `browser` has opened and left again: all but the last one of its commands `goto URL`, as far as they worked. The tabs show the last one, wherever it has led.
fn pages_between(arguments: &Value, result: &Value) -> Vec<ReadPage> {
    let commands = arguments["commands"].as_str().unwrap_or_default();
    let told = result["content"][0]["text"].as_str().unwrap_or_default();
    let mut pages: Vec<ReadPage> = commands
        .lines()
        .map(str::trim)
        .filter(|command| {
            told.lines()
                .any(|line| line.strip_prefix("✓ ") == Some(command))
        })
        .filter_map(|command| command.strip_prefix("goto "))
        .filter(|url| is_web(url))
        .map(|url| read_in_tab(url, ""))
        .collect();
    pages.pop();
    pages
}

/// Takes the pages agent-web-renderer has opened out of its result, since they are not meant for the agent.
fn pages_in(result: &mut Value) -> Vec<ReadPage> {
    let Some(metadata) = result["_meta"].as_object_mut() else {
        return Vec::new();
    };
    let pages = metadata.remove(PAGES).unwrap_or_default();
    if metadata.is_empty() {
        result.as_object_mut().map(|result| result.remove("_meta"));
    }
    let page = |page: &Value| {
        Some(ReadPage {
            url: page["url"].as_str().filter(|url| is_web(url))?.into(),
            title: page["title"].as_str().unwrap_or_default().into(),
            place: if page["browser"] == "agent" {
                ReadingPlace::AgentBrowser
            } else {
                ReadingPlace::PrivateSession
            },
        })
    };
    let pages = pages.as_array().into_iter().flatten();
    pages.filter_map(page).collect()
}

/// Whether this is the address of a web page. Local files and the browser's own pages are something else.
fn is_web(url: &str) -> bool {
    let is_web = ["http://", "https://"].iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    is_web && !url.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn lacks_browser(result: &Value) -> bool {
    result["isError"] == true
        && result["content"][0]["text"]
            .as_str()
            .is_some_and(|text| text.starts_with(NO_BROWSER))
}

/// What the agent is told to do with the tools there are; none if there are none.
fn instructions(has_renderer: bool, has_browser_mcp: bool) -> Option<String> {
    let parts = [
        (has_renderer, READING),
        (has_browser_mcp, CLICKING),
        (has_renderer, SHOWING),
    ];
    let wanted: Vec<&str> = parts
        .into_iter()
        .filter_map(|(is_there, text)| is_there.then_some(text))
        .collect();
    (!wanted.is_empty()).then(|| wanted.join("\n"))
}

/// The help of `riggy-browser`, with the instructions for all its tools.
pub fn help() -> String {
    format!(
        "riggy-browser: MCP server (stdio) for web pages. It passes on the tools of agent-web-renderer, which reads pages, and of Browser MCP, which clicks and types in the agent browser, and adds `show_page(url, reason, text, language)`, which shows a page to the user. Tools whose program is not installed are left out.\n\nUsage: riggy-browser [--help]\n\n# Instructions for the agent\n\n{}",
        instructions(true, true).unwrap_or_default()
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
    })
}

/// The page in the arguments of the tool, or what is wrong with them.
fn page(arguments: &Value, languages: &[Language]) -> Result<Page, String> {
    let argument = |name: &str| arguments[name].as_str().unwrap_or_default().trim();
    let url = argument("url");
    // Nothing else should be opened for the user.
    if !is_web(url) {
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
    use std::sync::atomic::{AtomicUsize, Ordering};

    use riggy_domain::ports::{CoreLink, Pipes};
    use riggy_domain::settings::{BrowserSettings, Settings};

    use super::super::serve;
    use super::*;

    /// A program with these tools. What a call returns depends on the tool:
    /// `slow` waits for a call of `fast`, unless there was one before, `end` ends the program, `browser` needs a browser, `read` names the pages in its arguments, everything else returns its arguments.
    struct FakeProgram {
        tools: &'static [&'static str],
        is_installed: bool,
        starts: AtomicUsize,
        has_browser: Arc<AtomicUsize>,
        /// What `browser` was asked to do.
        commands: Arc<Mutex<Vec<String>>>,
    }

    impl FakeProgram {
        fn new(tools: &'static [&'static str]) -> Self {
            Self {
                tools,
                is_installed: true,
                starts: AtomicUsize::new(0),
                has_browser: Arc::default(),
                commands: Arc::default(),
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
            let (requests, input) = std::io::pipe().unwrap();
            let (output, mut answers) = std::io::pipe().unwrap();
            let (tools, has_browser) = (self.tools, self.has_browser.clone());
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
                            "browser" if has_browser.load(Ordering::Relaxed) == 0 => {
                                failed("No browser is connected. Install it.")
                            }
                            "browser" => {
                                let wanted = &request["params"]["arguments"]["commands"];
                                commands
                                    .lock()
                                    .unwrap()
                                    .push(wanted.as_str().unwrap().into());
                                text(if wanted == "tab list" {
                                    "* 5 \"\" — https://example.org (yours)\n  6 \"\" — https://example.com"
                                        .into()
                                } else {
                                    request["params"]["arguments"].to_string()
                                })
                            }
                            "read" => {
                                let mut result = text("Read");
                                result["_meta"] =
                                    json!({ PAGES: request["params"]["arguments"]["pages"] });
                                result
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
    }

    /// Is there for the program once it has been started.
    #[derive(Default)]
    struct FakeBrowser(Arc<AtomicUsize>);

    impl AgentBrowser for FakeBrowser {
        fn start(&self, _: &BrowserSettings) -> Result<(), String> {
            self.0.fetch_add(1, Ordering::Relaxed);
            Ok(())
        }

        fn is_installed(&self, _: &BrowserSettings) -> bool {
            true
        }

        fn show(&self, _: &BrowserSettings, _: Option<&str>) -> Result<(), String> {
            unreachable!("the core shows pages")
        }
    }

    /// A core that shows every page but broken ones.
    struct FakeLink {
        event: Option<Event>,
        pages_read: Arc<Mutex<Vec<ReadPage>>>,
    }

    impl CoreLink for FakeLink {
        fn send(&mut self, request: &Request) -> Result<(), LinkClosed> {
            let page = match request {
                Request::ShowPage(page) => page,
                Request::HasRead(pages) => {
                    self.pages_read.lock().unwrap().extend(pages.clone());
                    return Ok(());
                }
                _ => unreachable!("nothing else is asked for"),
            };
            self.event = Some(if page.url.contains("broken") {
                Event::Trouble("no".into())
            } else {
                Event::PageShown(Answer::Speaking)
            });
            Ok(())
        }

        fn event(&mut self, _: Duration) -> Result<Option<Event>, LinkClosed> {
            Ok(self.event.take())
        }
    }

    /// The replies to `lines` in the order in which they come.
    fn conversation(
        renderer: &Arc<FakeProgram>,
        browser_mcp: &Arc<FakeProgram>,
        lines: &[Value],
    ) -> Vec<Value> {
        told_core(renderer, browser_mcp, lines).0
    }

    /// The replies, and the pages the core has learnt of.
    fn told_core(
        renderer: &Arc<FakeProgram>,
        browser_mcp: &Arc<FakeProgram>,
        lines: &[Value],
    ) -> (Vec<Value>, Vec<ReadPage>) {
        let pages_read = Arc::<Mutex<Vec<ReadPage>>>::default();
        let connect = |client: Client| {
            assert_eq!(client, Client::Browser("Codex".into()));
            Ok(Box::new(FakeLink {
                event: None,
                pages_read: pages_read.clone(),
            }) as Box<dyn CoreLink>)
        };
        let programs = Programs {
            renderer: renderer.clone(),
            browser_mcp: browser_mcp.clone(),
            browser: Box::new(FakeBrowser(browser_mcp.has_browser.clone())),
        };
        let browsing = Browsing::new(&connect, &Settings::default, programs);
        let greeting = json!({ "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-11-25", "clientInfo": { "name": "codex" } } });
        let input: String = std::iter::once(&greeting)
            .chain(lines)
            .map(|line| format!("{line}\n"))
            .collect();
        let mut output = Vec::new();
        serve(&browsing, input.as_bytes(), &mut output).unwrap();
        browsing.report_all(browsing.news_to_report.lock().unwrap().try_iter());
        browsing.leave();
        let replies = String::from_utf8(output).unwrap();
        let replies = replies.lines();
        let replies = replies.map(|line| serde_json::from_str(line).unwrap());
        let pages_read = pages_read.lock().unwrap().clone();
        (replies.collect(), pages_read)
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

        let missing = Arc::new(FakeProgram {
            is_installed: false,
            ..FakeProgram::new(&["render_page"])
        });
        let replies = conversation(&missing, &browser_mcp, &[list]);
        assert_eq!(names(&replies), ["browser"]);
        assert_eq!(replies[0]["result"]["instructions"], CLICKING);
        assert_eq!(missing.starts.load(Ordering::Relaxed), 0);
        assert_eq!(instructions(false, false), None);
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
    fn the_browser_starts_when_it_is_needed() {
        let renderer = Arc::new(FakeProgram::new(&["render_page"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let commands = json!({ "commands": "goto" });
        for _ in 0..2 {
            let replies = conversation(
                &renderer,
                &browser_mcp,
                &[call(1, "browser", commands.clone())],
            );
            assert_eq!(told(&replies, 1), commands.to_string());
        }
        assert_eq!(browser_mcp.has_browser.load(Ordering::Relaxed), 1);
        // The agent's tab closes when it leaves.
        let turn = ["goto", "tab list", "tab list", "tab close 5"];
        assert_eq!(*browser_mcp.commands.lock().unwrap(), turn.repeat(2));
    }

    #[test]
    fn the_core_learns_which_pages_were_read_and_the_agent_does_not() {
        let renderer = Arc::new(FakeProgram::new(&["read"]));
        let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
        let pages = json!([
            { "url": "https://example.net", "title": "News", "browser": "headless" },
            { "url": "https://example.net/mail", "title": "Mail", "browser": "agent" },
            { "url": "about:blank", "title": "", "browser": "agent" },
        ]);
        let (replies, mut read) = told_core(
            &renderer,
            &browser_mcp,
            &[
                call(1, "read", json!({ "pages": pages })),
                call(2, "browser", json!({ "commands": "goto" })),
                call(3, "browser", json!({ "commands": "click" })),
            ],
        );
        assert_eq!(reply(&replies, 1)["result"], text("Read"));
        read.sort_by(|one, other| one.url.cmp(&other.url));
        let page = |url: &str, title: &str, place| ReadPage {
            url: url.into(),
            title: title.into(),
            place,
        };
        assert_eq!(
            read,
            [
                page("https://example.net", "News", ReadingPlace::PrivateSession),
                page(
                    "https://example.net/mail",
                    "Mail",
                    ReadingPlace::AgentBrowser
                ),
                // The agent's own tab, once, and not that of the user.
                page("https://example.org", "", ReadingPlace::AgentBrowser),
            ]
        );
    }

    #[test]
    fn pages_that_one_call_opens_and_leaves_are_known() {
        let commands = json!({ "commands": "goto https://a.org\nget text\n goto https://b.org\ngoto https://broken.org\ngoto https://c.org" });
        let told = text(
            "✓ goto https://a.org\nPage text\n✓ goto https://b.org\n✗ goto https://broken.org\n✓ goto https://c.org",
        );
        let urls = |pages: Vec<ReadPage>| -> Vec<String> {
            pages.into_iter().map(|page| page.url).collect()
        };
        assert_eq!(
            urls(pages_between(&commands, &told)),
            ["https://a.org", "https://b.org"]
        );
        assert!(pages_between(&json!({}), &text("")).is_empty());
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
