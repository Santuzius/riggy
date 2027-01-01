use riggy_domain::agent::AgentId;

use super::super::fakes::{FakeEvents, SEEN_AT_FIRST};
use super::super::{Changes, MODERN_VERSION, UNSUPPORTED_VERSION, serve};
use super::*;

/// [Claude Code](https://code.claude.com/docs/en/mcp) cuts off what is longer.
const LONGEST: usize = 4096;

/// The replies to `lines`, and what was said by whom.
fn conversation(lines: &[Value]) -> (Vec<Value>, Vec<(String, Message)>) {
    let events = FakeEvents::default();
    let input: String = lines.iter().map(|line| format!("{line}\n")).collect();
    let mut output = Vec::new();
    let agent = Agent::new(&events, AgentId(7), Vec::new());
    let speaking = Speaking::new(agent, &Settings::default);
    serve(
        &speaking,
        &Changes::default(),
        input.as_bytes(),
        &mut output,
    )
    .unwrap();
    let replies = String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert_eq!(*events.left.lock().unwrap(), [AgentId(7)]);
    (replies, events.spoken.into_inner().unwrap())
}

fn call(id: u32, meta: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "_meta": meta, "name": "speak", "arguments": { "text": "Done.", "language": "English", "state": "done" } } })
}

#[test]
fn a_client_with_a_handshake_speaks() {
    let (replies, said) = conversation(&[
        json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "clientInfo": { "name": "claude-code" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        call(1, json!({})),
        call(2, json!({})),
    ]);
    assert_eq!(replies.len(), 3);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert!(replies[0]["result"]["instructions"].is_string());
    assert_eq!(
        replies[1]["result"],
        json!({ "content": [{ "type": "text", "text": "Delivered." }] })
    );
    let message = Message {
        text: "Done.".into(),
        language: Language::English,
        state: AgentState::Done,
        user: None,
    };
    let said_once = ("Claude Code".into(), message);
    assert_eq!(said, [said_once.clone(), said_once]);
}

#[test]
fn a_client_without_a_handshake_speaks() {
    let meta = |version: &str| json!({ "io.modelcontextprotocol/protocolVersion": version, "io.modelcontextprotocol/clientInfo": { "name": "x", "title": "Zed" } });
    let (replies, said) = conversation(&[
        json!({ "jsonrpc": "2.0", "id": "d", "method": "server/discover", "params": { "_meta": meta(MODERN_VERSION) } }),
        call(1, meta(MODERN_VERSION)),
        call(2, meta("1900-01-01")),
    ]);
    assert_eq!(
        replies[0]["result"]["supportedVersions"],
        json!([MODERN_VERSION])
    );
    assert!(replies[0]["result"]["instructions"].is_string());
    assert_eq!(replies[1]["result"]["resultType"], "complete");
    assert_eq!(replies[2]["error"]["code"], UNSUPPORTED_VERSION);
    assert_eq!(said.len(), 1);
    assert_eq!(said[0].0, "Zed");
}

#[test]
fn the_tool_is_described() {
    let (replies, said) =
        conversation(&[json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" })]);
    let tool = &replies[0]["result"]["tools"][0];
    assert_eq!(tool["name"], "speak");
    assert_eq!(tool["_meta"]["anthropic/alwaysLoad"], true);
    assert_eq!(tool["annotations"]["destructiveHint"], false);
    assert!(said.is_empty());
}

#[test]
fn switched_off_it_offers_nothing_until_it_is_on_again() {
    let is_on = AtomicBool::new(true);
    let settings = || {
        let mut settings = Settings::default();
        settings.servers.speaking = is_on.load(Ordering::Relaxed);
        settings
    };
    let events = FakeEvents::default();
    let speaking = Speaking::new(Agent::new(&events, AgentId(7), Vec::new()), &settings);
    assert!(!speaking.adapt());
    is_on.store(false, Ordering::Relaxed);
    assert!(speaking.adapt());
    assert_eq!(*events.left.lock().unwrap(), [AgentId(7)]);
    assert_eq!(speaking.tools(), (Vec::new(), false));
    assert_eq!(speaking.instructions(), None);
    let arguments = json!({ "text": "Done.", "language": "en", "state": "done" });
    assert!(speaking.speak(&arguments).contains("switched this off"));
    assert!(events.spoken.lock().unwrap().is_empty());
    is_on.store(true, Ordering::Relaxed);
    assert!(speaking.adapt());
    assert_eq!(speaking.tools().0.len(), 1);
    assert_eq!(speaking.speak(&arguments), "Delivered.");
}

#[test]
fn a_switch_reaches_the_agent_at_once() {
    use std::io::{BufRead, BufReader, pipe};
    let is_on = AtomicBool::new(true);
    let settings = || {
        let mut settings = Settings::default();
        settings.servers.speaking = is_on.load(Ordering::Relaxed);
        settings
    };
    let events = FakeEvents::default();
    let speaking = Speaking::new(Agent::new(&events, AgentId(7), Vec::new()), &settings);
    let changes = Changes::default();
    let (input, requests) = pipe().unwrap();
    let (answers, output) = pipe().unwrap();
    std::thread::scope(|scope| {
        let served = scope.spawn(|| serve(&speaking, &changes, BufReader::new(input), output));
        is_on.store(false, Ordering::Relaxed);
        changes.tell();
        let mut line = String::new();
        BufReader::new(answers).read_line(&mut line).unwrap();
        assert!(line.contains("notifications/tools/list_changed"));
        drop(requests);
        served.join().unwrap().unwrap();
    });
}

#[test]
fn wrong_arguments_are_named() {
    let error =
        |arguments: Value| message(&arguments, &[Language::English, Language::German]).unwrap_err();
    assert_eq!(error(json!({ "text": " " })), "The text is empty.");
    assert_eq!(
        error(json!({ "text": "Hi", "language": "tlh", "state": "done" })),
        "Error: unknown language \"tlh\"."
    );
    assert_eq!(
        error(json!({ "text": "Hi", "language": "de" })),
        "Error: unknown state \"\"."
    );
}

#[test]
fn only_languages_that_are_switched_on_are_spoken() {
    let french = json!({ "text": "Salut", "language": "fr", "state": "done" });
    assert_eq!(
        message(&french, &[Language::English, Language::German]).unwrap_err(),
        "Error: French is not switched on in Riggy's settings, only en, de."
    );
    assert!(message(&french, &[Language::French]).is_ok());
    let mut settings = Settings::default();
    settings.speech.languages = vec![Language::French];
    let tool = speak_tool(&settings);
    assert_eq!(
        tool["inputSchema"]["properties"]["language"]["enum"],
        json!(["fr"])
    );
}

#[test]
fn every_instruction_has_its_switch() {
    let mut settings = Settings::default();
    assert_eq!(
        instructions(&settings).unwrap(),
        [SPEAKING, WHILE_WORKING, COMPACTING, THINKING, GREETING].join("\n")
    );
    settings.agents.speak_while_working = false;
    assert_eq!(
        instructions(&settings).unwrap(),
        [
            SPEAKING,
            ONLY_FIRST_AND_LAST,
            COMPACTING,
            THINKING,
            GREETING
        ]
        .join("\n")
    );
    settings.start.with_greeting = false;
    settings.agents.instructions = false;
    assert_eq!(
        instructions(&settings).unwrap(),
        [COMPACTING, THINKING].join("\n")
    );
    settings.agents.compacting = Suggestions::SuggestAloud;
    assert_eq!(
        instructions(&settings).unwrap(),
        [COMPACTING, COMPACTING_ALOUD, THINKING].join("\n")
    );
    settings.agents.compacting = Suggestions::Off;
    assert_eq!(instructions(&settings).unwrap(), THINKING);
    assert!(help(&settings).contains(SPEAKING));
    settings.agents.thinking = Suggestions::SuggestAloud;
    assert_eq!(
        instructions(&settings).unwrap(),
        [THINKING, THINKING_ALOUD].join("\n")
    );
    settings.agents.thinking = Suggestions::Off;
    assert_eq!(instructions(&settings), None);
}

#[test]
fn no_agent_gets_only_a_part_of_the_instructions() {
    let mut all = Settings::default();
    all.agents.compacting = Suggestions::SuggestAloud;
    all.agents.thinking = Suggestions::SuggestAloud;
    for speak_while_working in [true, false] {
        all.agents.speak_while_working = speak_while_working;
        assert!(instructions(&all).unwrap().chars().count() < LONGEST);
    }
    let (first, _) = SPEAKING.split_once("\n\n").unwrap();
    assert!(first.chars().count() <= SEEN_AT_FIRST);
}
