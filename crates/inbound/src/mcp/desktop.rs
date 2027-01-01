//! A desktop without a screen for each agent, on which it uses programs with windows. The tools are those of agent-kwin, which are passed on.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::messages::McpServer;
use riggy_domain::ports::ToolProgram;
use serde_json::{Value, json};

use super::passing::{Absence, PassedOn, Running};
use super::{Agent, Effect, Present, Tools, annotations, failed};

const DESKTOP: &str = include_str!("instructions/desktop.md");
/// How long an agent waits for the tools if they are not known yet.
const LIST: Duration = Duration::from_secs(8);
/// How long a call may take. The longest are those that wait for something to appear.
const CALL: Duration = Duration::from_secs(120);
/// Small enough that agents see pictures of it in full size, so that a point in the picture is the same point on the desktop.
const SIZE: (u32, u32) = (1440, 900);
/// The tools that agents get. Left out are the one that takes over the user's own desktop, and those that hardly any task needs: each costs the agent context.
const PASSED: [&str; 18] = [
    "app_launch",
    "app_log",
    "session_stop",
    "element_query",
    "element_act",
    "window_list",
    "window_focus",
    "window_place",
    "window_close",
    "screen_capture",
    "pointer_click",
    "pointer_move",
    "pointer_scroll",
    "pointer_drag",
    "keyboard_press",
    "keyboard_type",
    "clipboard_read",
    "clipboard_write",
];
const START: &str = "session_start";
/// The characters of a text that an agent gets at most.
const LONGEST: usize = 20_000;
/// What the program adds to its advice to start a desktop. Agents do not have that tool.
const OTHER_WAY: &str = " (virtual) or session_connect (live desktop)";

/// Gives an agent a program of its own, which makes the desktop.
pub type NewDesktop = Box<dyn Fn() -> Arc<dyn ToolProgram> + Send + Sync>;

pub struct OnDesktop<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    new: &'a NewDesktop,
    /// None while the user has switched this server off.
    program: Mutex<Option<Arc<PassedOn>>>,
}

impl<'a> OnDesktop<'a> {
    pub fn new(agent: Agent<'a>, settings: &'a Present<'a>, new: &'a NewDesktop) -> Self {
        let program = settings().servers.desktop.then(|| PassedOn::new(new()));
        Self {
            agent,
            settings,
            new,
            program: Mutex::new(program),
        }
    }

    fn program(&self) -> Option<Arc<PassedOn>> {
        self.program.lock().unwrap().clone()
    }

    fn running(&self, until: Instant) -> Result<Arc<Running>, String> {
        let program = self
            .program()
            .ok_or("The user has switched the desktop off in Riggy's settings.")?;
        program.start(&self.agent.caller().name);
        program.running(until).map_err(|absence| match absence {
            Absence::StillStarting => "The desktop still starts. Try again.".into(),
            Absence::Failed(reason) => format!("There is no desktop: {reason}."),
        })
    }

    fn result(&self, tool: &str, arguments: &Value) -> Result<Value, String> {
        let running = self.running(Instant::now() + LIST)?;
        let call = |tool: &str, arguments: &Value| {
            running
                .call_within(Some(CALL), tool, arguments)
                .map_err(|reason| format!("The desktop has a fault: {reason}."))
        };
        if tool == START {
            return call(START, &desktop(arguments));
        }
        // The first program brings the desktop with it.
        if tool == "app_launch" {
            let present = call("session_info", &json!({}))?;
            if present["structuredContent"]["session"].is_null() {
                let started = call(START, &desktop(&json!({})))?;
                if started["isError"] == true {
                    return Ok(started);
                }
            }
        }
        call(tool, arguments)
    }
}

impl Tools for OnDesktop<'_> {
    const NAME: &'static str = McpServer::Desktop.name();
    const TITLE: &'static str = "Riggy's desktop for agents";
    const SIDE_BY_SIDE: bool = false;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        self.program().map(|_| DESKTOP.into())
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let Some(program) = self.program() else {
            return (Vec::new(), false);
        };
        let (mut tools, _) = program.tools(Instant::now());
        if tools.is_empty() {
            program.start(&self.agent.caller().name);
            (tools, _) = program.tools(Instant::now() + LIST);
        }
        (offered(&tools), false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        (tool == START || PASSED.contains(&tool)).then(|| {
            let mut result = self.result(tool, arguments).unwrap_or_else(failed);
            tidy(&mut result);
            result
        })
    }

    fn adapt(&self) -> bool {
        let is_on = (self.settings)().servers.desktop;
        let mut program = self.program.lock().unwrap();
        if program.is_some() == is_on {
            return false;
        }
        let before = std::mem::replace(&mut *program, is_on.then(|| PassedOn::new((self.new)())));
        if let Some(before) = before {
            before.end();
        }
        true
    }

    fn leave(&self) {
        self.agent.leave();
        if let Some(program) = self.program() {
            program.end();
        }
    }
}

/// Makes a result of the program fit for an agent.
fn tidy(result: &mut Value) {
    // It says the same as the text once more.
    if let Some(result) = result.as_object_mut() {
        result.remove("structuredContent");
    }
    for part in result["content"].as_array_mut().into_iter().flatten() {
        if let Some(Value::String(text)) = part.get_mut("text") {
            *text = text.replace(OTHER_WAY, "");
            if let Some((end, _)) = text.char_indices().nth(LONGEST) {
                text.truncate(end);
                text.push_str("\n\nThe rest is left out. Ask for less, for example with `query` or `role` in the `locator`.");
            }
        }
    }
}

/// What the program is asked for when an agent wants a desktop.
fn desktop(asked: &Value) -> Value {
    let (width, height) = SIZE;
    let asked = |name: &str, usual: Value| match &asked[name] {
        Value::Null => usual,
        value => value.clone(),
    };
    json!({
        "screen_width": asked("screen_width", width.into()),
        "screen_height": asked("screen_height", height.into()),
        "output_count": asked("output_count", 1.into()),
        "home": asked("home", "isolated".into()),
        "enable_xwayland": true,
        // One of its own, apart from the user's.
        "enable_clipboard": true,
    })
}

/// The tools of the program as agents get them: without the description of the results, which would be more than half of it.
fn offered(tools: &[Value]) -> Vec<Value> {
    let found = PASSED
        .iter()
        .filter_map(|name| tools.iter().find(|tool| tool["name"] == *name));
    let mut offered: Vec<Value> = found
        .map(|tool| {
            let mut input = tool["inputSchema"].clone();
            if let Some(capture) = input.pointer_mut("/properties/capture") {
                *capture = json!({
                    "type": "object",
                    "description": "Also take pictures of the desktop, so many milliseconds after the action.",
                    "properties": { "delays_ms": { "type": "array", "items": { "type": "integer" } } },
                    "required": ["delays_ms"],
                });
            }
            json!({
                "name": tool["name"],
                "description": tool["description"],
                "inputSchema": input,
                "annotations": tool["annotations"],
            })
        })
        .collect();
    if !offered.is_empty() {
        offered.insert(1, start_tool());
    }
    offered
}

fn start_tool() -> Value {
    let (width, height) = SIZE;
    let number = |usual: u32, description: &str| json!({ "type": "integer", "minimum": 1, "default": usual, "description": description });
    json!({
        "name": START,
        "description": "Start your desktop in another way than usual; `app_launch` starts the usual one by itself. There is one at a time.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "screen_width": number(width, "Of each screen, in pixels."),
                "screen_height": number(height, "Of each screen, in pixels."),
                "output_count": number(1, "How many screens there are side by side."),
                "home": {
                    "type": "string",
                    "enum": ["isolated", "host"],
                    "default": "isolated",
                    "description": "The home folder of the programs: isolated is an empty one that goes with the desktop, host that of the user with their settings.",
                },
            },
        },
        "annotations": annotations(Effect::Riggy),
    })
}

/// The help of `riggy mcp desktop`.
pub fn help() -> String {
    format!(
        "riggy mcp desktop: MCP server (stdio) with which an agent uses programs with windows on a desktop of its own that nobody sees. It needs KDE Plasma 6. The tools are `{START}` and those of agent-kwin: {}.\n\nUsage: riggy mcp desktop [--help]\n\n# Instructions for the agent\n\n{DESKTOP}",
        PASSED.map(|name| format!("`{name}`")).join(", ")
    )
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};

    use riggy_domain::agent::AgentId;
    use riggy_domain::ports::Pipes;
    use riggy_domain::settings::Settings;

    use super::super::fakes::{FakeEvents, SEEN_AT_FIRST, conversation};
    use super::super::{Changes, serve};
    use super::*;

    /// Answers as agent-kwin does, and keeps what it was asked for. At its end it says so.
    #[derive(Default)]
    struct FakeKwin {
        calls: Arc<Mutex<Vec<(String, Value)>>>,
        ended: Arc<Mutex<bool>>,
    }

    impl ToolProgram for FakeKwin {
        fn name(&self) -> &str {
            "agent-kwin"
        }

        fn is_installed(&self) -> bool {
            true
        }

        fn start(&self) -> Result<Pipes, String> {
            let (requests, input) = std::io::pipe().unwrap();
            let (output, mut answers) = std::io::pipe().unwrap();
            let (calls, ended) = (self.calls.clone(), self.ended.clone());
            std::thread::spawn(move || {
                let mut has_session = false;
                for line in BufReader::new(requests).lines().map_while(Result::ok) {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let params = &request["params"];
                    let result = match request["method"].as_str().unwrap() {
                        "tools/list" => {
                            let tool = |name: &str| json!({ "name": name, "description": name, "outputSchema": {}, "inputSchema": { "properties": { "capture": { "properties": { "region": {} } } } } });
                            let names = [
                                "session_connect",
                                "session_start",
                                "app_launch",
                                "pointer_click",
                            ];
                            json!({ "tools": names.map(tool) })
                        }
                        "tools/call" => {
                            let name = params["name"].as_str().unwrap();
                            has_session |= name == START;
                            calls
                                .lock()
                                .unwrap()
                                .push((name.into(), params["arguments"].clone()));
                            let session = has_session.then_some("here");
                            json!({ "content": [{ "type": "text", "text": name }], "structuredContent": { "session": session } })
                        }
                        _ => json!({}),
                    };
                    if !request["id"].is_null() {
                        let answer = json!({ "id": request["id"], "result": result });
                        writeln!(answers, "{answer}").unwrap();
                    }
                }
                *ended.lock().unwrap() = true;
            });
            Ok(Pipes {
                input: Box::new(input),
                output: Box::new(BufReader::new(output)),
            })
        }

        fn known_tools(&self) -> Option<Vec<Value>> {
            None
        }

        fn keep_tools(&self, _: &[Value]) {}
    }

    /// The answers to these calls, what the program was asked for, and whether it has ended afterwards.
    fn answers(is_on: bool, calls: &[(&str, Value)]) -> (Vec<Value>, Vec<(String, Value)>, bool) {
        let settings = || {
            let mut settings = Settings::default();
            settings.servers.desktop = is_on;
            settings
        };
        let kwin = Arc::new(FakeKwin::default());
        let given = kwin.clone();
        let new: NewDesktop = Box::new(move || given.clone());
        let events = FakeEvents::default();
        let on_desktop =
            OnDesktop::new(Agent::new(&events, AgentId(1), Vec::new()), &settings, &new);
        let mut lines = vec![
            json!({ "id": 0, "method": "initialize", "params": {} }),
            json!({ "id": 1, "method": "tools/list" }),
        ];
        lines.extend(calls.iter().map(|(tool, arguments)| {
            let params = json!({ "name": tool, "arguments": arguments });
            json!({ "id": 2, "method": "tools/call", "params": params })
        }));
        let answers = conversation(&lines, true, |input, output| {
            serve(&on_desktop, &Changes::default(), input, output).unwrap();
        });
        let by = Instant::now() + Duration::from_secs(5);
        while is_on && !*kwin.ended.lock().unwrap() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(5));
        }
        let asked = kwin.calls.lock().unwrap().clone();
        let ended = *kwin.ended.lock().unwrap();
        (answers, asked, ended)
    }

    #[test]
    fn the_first_program_brings_a_desktop_that_ends_with_the_agent() {
        let launch = ("app_launch", json!({ "command": "kcalc" }));
        let (answers, asked, ended) = answers(true, &[launch.clone(), launch]);
        let names: Vec<_> = asked.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(
            names,
            [
                "session_info",
                "session_start",
                "app_launch",
                "session_info",
                "app_launch"
            ]
        );
        assert_eq!(asked[1].1["home"], "isolated");
        assert_eq!(asked[1].1["screen_width"], 1440);
        assert_eq!(asked[2].1["command"], "kcalc");
        let result = &answers[2]["result"];
        assert_eq!(result["content"][0]["text"], "app_launch");
        assert!(result["structuredContent"].is_null());
        assert!(ended);
    }

    #[test]
    fn an_agent_gets_no_way_to_the_desktop_of_the_user() {
        let connect = ("session_connect", json!({}));
        let start = (START, json!({ "home": "host", "default_live": true }));
        let (answers, asked, _) = answers(true, &[connect, start]);
        let tools = answers[1]["result"]["tools"].as_array().unwrap();
        let names: Vec<_> = tools.iter().map(|tool| &tool["name"]).collect();
        assert_eq!(names, ["app_launch", START, "pointer_click"]);
        assert!(tools.iter().all(|tool| tool["outputSchema"].is_null()));
        let capture = &tools[2]["inputSchema"]["properties"]["capture"]["properties"];
        assert!(capture["region"].is_null() && capture["delays_ms"].is_object());
        assert_eq!(answers[2]["error"]["code"], super::super::UNKNOWN_METHOD);
        assert_eq!(asked.len(), 1);
        assert_eq!(asked[0].1["home"], "host");
        assert!(asked[0].1["default_live"].is_null());
    }

    #[test]
    fn a_desktop_that_is_switched_off_starts_nothing() {
        let launch = ("app_launch", json!({ "command": "kcalc" }));
        let (answers, asked, _) = answers(false, &[launch]);
        assert!(answers[0]["result"]["instructions"].is_null());
        assert_eq!(answers[1]["result"]["tools"], json!([]));
        assert_eq!(answers[2]["result"]["isError"], true);
        assert!(asked.is_empty());
    }

    #[test]
    fn a_result_is_cut_and_names_only_tools_that_agents_have() {
        let long = "ä".repeat(LONGEST + 1);
        let advice = format!("Call session_start{OTHER_WAY}.");
        let texts = [advice, long].map(|text| json!({ "type": "text", "text": text }));
        let picture = json!({ "type": "image", "data": "abc" });
        let mut result =
            json!({ "content": [texts[0], texts[1], picture], "structuredContent": {} });
        tidy(&mut result);
        let text = |number: usize| result["content"][number]["text"].as_str().unwrap();
        assert_eq!(text(0), "Call session_start.");
        assert!(text(1).starts_with("ää") && text(1).ends_with("`locator`."));
        assert_eq!(result["content"][2], picture);
        assert!(result.get("structuredContent").is_none());
    }

    #[test]
    fn the_instructions_fit() {
        assert!(DESKTOP.chars().count() < 4096);
        let first = DESKTOP.split("\n\n").next().unwrap();
        assert!(first.chars().count() <= SEEN_AT_FIRST);
    }
}
