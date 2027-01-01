use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use riggy_domain::agent::AgentId;
use riggy_domain::agent_browser::{BrowserChange, BrowserChoices, NONE};
use riggy_domain::clicking::{Course, Gain, Step};
use riggy_domain::ports::{AgentBrowser, Hands, Pipes, ToolProgram, WebPages};
use riggy_domain::reading::{Failure, Loaded, Manners, Pictures, Visit};
use riggy_domain::settings::{BrowserSettings, Settings};
use riggy_services::reading::Reader;
use serde_json::json;

use super::super::fakes::{FakeEvents, SEEN_AT_FIRST};
use super::super::{Changes, serve};
use super::connecting::{Browser, Reach, START, browser_of, browsers};
use super::*;
use crate::mcp::passing::PassedOn;
use crate::mcp::text;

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
    fn while_marked(&self, _: &BrowserSettings, work: &mut dyn FnMut(&str)) -> Result<(), String> {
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

fn programs(browser_mcp: &Arc<FakeProgram>) -> Programs {
    let browser_mcp = browser_mcp.clone();
    let browser = Box::new(browser_mcp.agent_browser.clone());
    Programs::new(
        Box::new(move |_| browser_mcp.clone()),
        None,
        browser,
        Arc::new(Reader::new(Box::new(Web), String::new())),
    )
}

/// A web without any pages.
struct Web;

impl WebPages for Web {
    fn manners(&self, _: &str) -> Manners {
        Manners::default()
    }

    fn load(&self, visit: &Visit) -> Result<Loaded, Failure> {
        Err(Failure::Other(format!("{} is not there", visit.address)))
    }

    fn pictures(&self, _: &Visit) -> Result<Pictures, Failure> {
        unreachable!("nobody asks for them")
    }
}

#[test]
fn pages_are_read_also_without_browser_mcp() {
    let browser_mcp = Arc::new(FakeProgram {
        is_installed: false,
        ..FakeProgram::new(&["browser"])
    });
    let events = FakeEvents::default();
    let programs = programs(&browser_mcp);
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    let browsing = Browsing::new(agent, &Settings::default, &programs);
    let (tools, _) = browsing.tools();
    let names: Vec<_> = tools.iter().map(|tool| &tool["name"]).collect();
    assert_eq!(names, ["read_page", "show_page"]);
    let answer = browsing.call("read_page", &json!({ "address": "https://a.org" }));
    let answer = answer.unwrap()["content"][0]["text"].to_string();
    assert!(answer.contains("is not there"), "{answer}");
    assert_eq!(browser_mcp.starts.load(Ordering::Relaxed), 0);
}

/// The replies to `lines` in the order in which they come.
fn conversation(browser_mcp: &Arc<FakeProgram>, lines: &[Value]) -> Vec<Value> {
    let events = FakeEvents::default();
    let programs = programs(browser_mcp);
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
    let commands = "tab new https://a.org/b\nclick e12\n  goto \"c.org\"\ntab new\nfind \"goto d\"";
    assert_eq!(opened(commands), ["https://a.org/b", "c.org"]);
}

#[test]
fn the_tools_of_browser_mcp_and_its_own_are_offered() {
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let list = json!({ "id": 1, "method": "tools/list" });
    let names = |replies: &[Value]| -> Vec<String> {
        let tools = reply(replies, 1)["result"]["tools"].as_array().unwrap();
        tools
            .iter()
            .map(|tool| tool["name"].as_str().unwrap().to_owned())
            .collect()
    };
    let replies = conversation(&browser_mcp, std::slice::from_ref(&list));
    assert_eq!(names(&replies), ["read_page", "browser", "show_page"]);
    let hints = |hint: &str| {
        let tools = &reply(&replies, 1)["result"]["tools"];
        [0, 1, 2].map(|tool| tools[tool]["annotations"][hint] == true)
    };
    assert_eq!(hints("readOnlyHint"), [true, false, false]);
    assert_eq!(hints("destructiveHint"), [false, true, false]);

    let mut without = FakeProgram::new(&["browser"]);
    without.agent_browser.is_missing = true;
    let replies = conversation(&Arc::new(without), &[list]);
    assert_eq!(names(&replies), ["read_page", "browser"]);
    let told = format!("{READING}\n{PASSED_CLICKING}");
    assert_eq!(replies[0]["result"]["instructions"], told);
    assert!(PAGES.trim_end().chars().count() <= SEEN_AT_FIRST);
    assert!(instructions(true, Some(CLICKING)).starts_with(PAGES));
}

#[test]
fn known_tools_are_offered_while_browser_mcp_still_starts() {
    let browser_mcp = Arc::new(FakeProgram::new(&["browser", "new"]));
    browser_mcp.keep_tools(&[named("browser")]);
    let events = FakeEvents::default();
    let programs = programs(&browser_mcp);
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    let browsing = Browsing::new(agent, &Settings::default, &programs);
    let names = |tools: &[Value]| -> Vec<String> {
        let name = |tool: &Value| tool["name"].as_str().unwrap().to_owned();
        tools.iter().map(name).collect()
    };
    let held = browser_mcp.held.lock().unwrap();
    let (told, more_come) = browsing.tools();
    assert_eq!(names(&told), ["read_page", "browser", "show_page"]);
    assert_eq!(told[1]["annotations"]["destructiveHint"], true);
    assert!(more_come);
    // Without waiting for it.
    assert_eq!(browsing.call("nowhere", &Value::Null), None);
    drop(held);
    // It was updated meanwhile.
    assert!(browsing.all_there(&told));
    let (told, more_come) = browsing.tools();
    assert_eq!(names(&told), ["read_page", "browser", "new", "show_page"]);
    assert!(!more_come && !browsing.all_there(&told));
    assert_eq!(browser_mcp.known_tools().unwrap().len(), 2);
}

#[test]
fn tools_are_learned_once() {
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let programs = programs(&browser_mcp);
    for _ in 0..2 {
        programs.learn(&BrowserSettings::default());
    }
    assert_eq!(browser_mcp.known_tools().unwrap(), [named("browser")]);
    assert_eq!(browser_mcp.starts.load(Ordering::Relaxed), 1);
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
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let hands = Arc::new(FakeHands::default());
    let mut programs = programs(&browser_mcp);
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
    let browser_mcp = Arc::new(FakeProgram::new(&["browser", "slow", "fast", "other"]));
    // The program itself holds "slow" back until "fast" comes, so one after the other this would never end.
    let replies = conversation(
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
    assert_eq!(browser_mcp.starts.load(Ordering::Relaxed), 1);
}

#[test]
fn each_agent_has_its_own_browser_mcp() {
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let events = FakeEvents::default();
    let programs = programs(&browser_mcp);
    let connected = |id| {
        let agent = Agent::new(&events, AgentId(id), Vec::new());
        let browsing = Browsing::new(agent, &Settings::default, &programs);
        // Not always the last word, since the tools are known after the first time.
        let (tools, _) = browsing.tools();
        assert!(tools.len() == 3 && !browsing.all_there(&tools));
        browsing
    };
    let starts = || browser_mcp.starts.load(Ordering::Relaxed);
    let (first, second) = (connected(1), connected(2));
    assert_eq!(starts(), 2);
    first.leave();
    drop(first);
    // The other one is not disturbed.
    let used = |agent: &Browsing| agent.call("browser", &json!({ "commands": "goto" }));
    assert!(used(&second).unwrap()["isError"] != true);
    second.leave();
    assert_eq!(used(&second).unwrap()["isError"], true);
    assert_eq!(starts(), 2);
}

#[test]
fn switched_off_nothing_runs_behind_it() {
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let events = FakeEvents::default();
    let programs = programs(&browser_mcp);
    let is_on = AtomicBool::new(false);
    let settings = || {
        let mut settings = Settings::default();
        settings.servers.browsing = is_on.load(Ordering::Relaxed);
        settings
    };
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    let browsing = Browsing::new(agent, &settings, &programs);
    let starts = || browser_mcp.starts.load(Ordering::Relaxed);
    assert_eq!(browsing.tools(), (Vec::new(), false));
    assert_eq!(browsing.instructions(), None);
    let used = || {
        let result = browsing.call("browser", &json!({ "commands": "goto" }));
        result.unwrap()["isError"] != true
    };
    assert!(!used());
    assert_eq!(starts(), 0);
    assert!(!browsing.adapt());

    is_on.store(true, Ordering::Relaxed);
    assert!(browsing.adapt());
    assert_eq!(browsing.tools().0.len(), 3);
    assert!(used());
    is_on.store(false, Ordering::Relaxed);
    assert!(browsing.adapt());
    // The agent's tab is closed.
    let last = browser_mcp.commands.lock().unwrap().last().cloned();
    assert_eq!(last.unwrap(), "tab close 5");
    assert!(!used());
    assert_eq!(starts(), 1);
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
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let commands = json!({ "commands": "goto" });
    for _ in 0..2 {
        let replies = conversation(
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
    let browser_mcp = Arc::new(FakeProgram::new(&["browser"]));
    let show = |id, url: &str, reason: &str| {
        call(
            id,
            "show_page",
            json!({ "url": url, "reason": reason, "text": "Please sign in.", "language": "en" }),
        )
    };
    let replies = conversation(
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
