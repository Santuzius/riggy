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
    let on_desktop = OnDesktop::new(Agent::new(&events, AgentId(1), Vec::new()), &settings, &new);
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
    let mut result = json!({ "content": [texts[0], texts[1], picture], "structuredContent": {} });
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
