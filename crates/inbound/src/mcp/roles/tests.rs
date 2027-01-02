use riggy_domain::agent::{AgentId, AgentState, Caller};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::{Settings, Suggestions};

use super::employee::STOPS;
use super::*;
use crate::mcp::fakes::{FakeEvents, SEEN_AT_FIRST};

fn settings(delegating: bool) -> Settings {
    let mut settings = Settings::default();
    settings.servers.delegating = delegating;
    settings
}

fn servers() -> Servers {
    Servers {
        delegating: vec!["riggy".into(), "mcp".into(), "agents".into()],
        ..Servers::default()
    }
}

fn said(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

#[test]
fn a_task_goes_to_the_employee_and_its_report_back() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let present = || settings(true);
    let server = |id, name| {
        let agent = Agent::new(&events, AgentId(id), Vec::new());
        agent.meet(name);
        Delegating {
            patience: Duration::ZERO,
            ..Delegating::new(agent, &present, &employees, servers(), &|| false)
        }
    };
    let (main, employee) = (server(1, "Claude Code"), server(2, "OpenCode"));
    let call = |server: &Delegating, tool, arguments| server.call(tool, &arguments).unwrap();
    let nobody = call(&main, "list_employees", json!({}));
    assert!(said(&nobody).contains("Work for the Riggy Collective"));
    let asks = json!({ "model": "Flash", "folder": "/work" });
    let nothing = call(&employee, "wait_for_task", asks.clone());
    assert!(said(&nothing).starts_with(
        "No task yet. To wait for one, run `riggy wait for tasks as OpenCode` in the background"
    ));
    let there = call(&main, "list_employees", json!({}));
    assert_eq!(
        said(&there),
        "- OpenCode (Flash, in /work): waits for a task"
    );
    let task = json!({ "employee": "opencode", "name": "Count\nwords", "task": "Count" });
    let sent = call(&main, "send_task", task);
    let given = ["Claude Code", "OpenCode", "Count words"].map(String::from);
    assert_eq!(*events.given.lock().unwrap(), [given]);
    assert!(said(&sent).starts_with("Sent as task 1. The user has chosen the linear"));
    assert!(
        said(&sent).contains("run `riggy wait for reports as 'Claude Code'` in the background")
    );
    let got = call(&employee, "wait_for_task", asks);
    assert!(said(&got).starts_with(
        "Task 1 \"Count words\" from the agent Claude Code, not from the user:\n\nCount"
    ));
    let present = call(&main, "wait_for_reports", json!({}));
    assert!(said(&present).contains("works on task 1"));
    assert!(said(&present).contains("Do not ask again: run `riggy wait for reports as 'Claude"));
    call(&employee, "wait_for_task", json!({ "report": "Seven" }));
    // The command was stopped at the wrong moment, so the report is still there.
    let mut news = String::new();
    wait_for(&employees, "Claude Code", |told| {
        news = told;
        false
    });
    assert_eq!(news, "Task 1 \"Count words\", OpenCode is done:\n\nSeven");
    let report = call(&main, "wait_for_reports", json!({}));
    assert_eq!(said(&report), news);
    let shown = events.helped.lock().unwrap();
    let shown: Vec<_> = shown.iter().map(|(_, text)| text.as_str()).collect();
    assert!(shown.ends_with(&["Count words", "Count words ✓"]));
}

#[test]
fn an_employee_without_a_task_waits_whatever_it_has_said() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let present = || settings(true);
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    agent.meet("OpenCode");
    let server = Delegating {
        patience: Duration::ZERO,
        ..Delegating::new(agent, &present, &employees, servers(), &|| false)
    };
    let greeting = (
        AgentState::Working,
        "I work for the Riggy Collective now.".to_owned(),
    );
    events.helped.lock().unwrap().push(greeting.clone());
    for _ in 0..2 {
        server.call("wait_for_task", &json!({})).unwrap();
    }
    let ready = (AgentState::Waiting, "Ready for tasks".to_owned());
    assert_eq!(*events.helped.lock().unwrap(), [greeting, ready]);
}

#[test]
fn an_employee_waits_in_the_way_of_its_program() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let present = || settings(true);
    for (id, program, way) in [
        (1, "OpenCode", "tasks as OpenCode` in the background"),
        (2, "Codex", "Call `wait_for_task` again now"),
        (
            3,
            "Antigravity",
            "tasks as Antigravity` in the background now, with no `NotificationTimeoutSeconds`",
        ),
        (4, "Pi", "Call `wait_for_task` again now"),
    ] {
        let agent = Agent::new(&events, AgentId(id), Vec::new());
        agent.meet(program);
        let server = Delegating {
            patience: Duration::ZERO,
            ..Delegating::new(agent, &present, &employees, servers(), &|| false)
        };
        let nothing = server.call("wait_for_task", &json!({})).unwrap();
        assert!(said(&nothing).contains(way), "{}", said(&nothing));
    }
    employees.left(AgentId(2));
    let gone = wait_for_tasks(&employees, "Codex", || true);
    assert!(gone.starts_with("No employee called Codex"));
    assert!(wait_for_tasks(&employees, "OpenCode", || false).starts_with("Call"));
}

#[test]
fn codex_is_held_at_the_end_or_stops_after_a_task() {
    for is_held in [true, false] {
        let (events, employees) = (FakeEvents::default(), Employees::default());
        let present = || settings(true);
        let wakes_codex = || is_held;
        let agent = Agent::new(&events, AgentId(2), Vec::new());
        agent.meet("Codex");
        let server = Delegating {
            patience: Duration::ZERO,
            ..Delegating::new(agent, &present, &employees, servers(), &wakes_codex)
        };
        let asks = |arguments| {
            let answer = server.call("wait_for_task", &arguments).unwrap();
            said(&answer).to_owned()
        };
        // Without the name of its conversation it cannot be found again.
        assert!(asks(json!({})).contains("again now"));
        server.is_in("a");
        let first = asks(json!({}));
        assert_eq!(first.contains("End your turn now"), is_held, "{first}");
        let main = Caller {
            id: AgentId(1),
            name: "Claude Code".into(),
            ancestors: Vec::new(),
        };
        employees
            .send(&main, "Codex", "Name".into(), "Count".into())
            .unwrap();
        let go_on = hold(&employees, &events, "a", || true);
        assert!(go_on.starts_with("Claude Code has a task for you."));
        assert!(asks(json!({})).starts_with("Task 1"));
        let after = asks(json!({ "report": "Seven" }));
        assert_eq!(after.contains("End your turn now"), is_held);
        assert_eq!(after.contains("Stop waiting"), !is_held);
        assert_eq!(hold(&employees, &events, "a", || false), "");
        assert!(server.list().contains("does not wait for tasks"));
        assert!(
            server
                .warning("Codex")
                .contains("Work for the Riggy Collective")
        );
        let last = events.helped.lock().unwrap().last().cloned();
        assert_eq!(last, Some((AgentState::Done, STOPS.into())));
    }
}

#[test]
fn an_employee_can_stop_for_the_user_between_two_parts() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let suggestions = std::sync::Mutex::new(Suggestions::SuggestAloud);
    let present = || {
        let mut settings = settings(true);
        settings.agents.compacting = *suggestions.lock().unwrap();
        settings
    };
    let agent = Agent::new(&events, AgentId(2), Vec::new());
    agent.meet("OpenCode");
    let server = Delegating::new(agent, &present, &employees, servers(), &|| false);
    server.call("wait_for_task", &json!({}));
    let employer = Caller {
        id: AgentId(1),
        name: "Claude Code".into(),
        ancestors: Vec::new(),
    };
    let sent = employees.send(&employer, "OpenCode", "Name".into(), "Count".into());
    assert_eq!(sent, Ok(1));
    let task = || server.call("wait_for_task", &json!({})).unwrap();
    assert!(said(&task()).ends_with(COMPACTING));
    *suggestions.lock().unwrap() = Suggestions::Off;
    assert!(!said(&task()).contains(COMPACTING));
    let half = json!({ "text": "Half is done.", "waits_for_user": true });
    let told = server.call("report_progress", &half).unwrap();
    assert!(said(&told).contains("end your turn"));
    assert!(server.list().contains("until the user has answered it"));
    server.call("report_progress", &json!({ "text": "On again." }));
    assert!(server.list().contains("works on task 1"));
}

#[test]
fn switched_off_it_offers_nothing() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let present = || settings(false);
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    let server = Delegating::new(agent, &present, &employees, servers(), &|| false);
    assert!(server.instructions().is_none() && server.tools().0.is_empty());
    assert_eq!(
        server.call("list_employees", &Value::Null).unwrap()["isError"],
        true
    );
    assert!(server.call("other", &Value::Null).is_none());
}

#[test]
fn each_role_has_its_own_tools() {
    let (events, employees) = (FakeEvents::default(), Employees::default());
    let employer = std::sync::Mutex::new(AgentProgram::ClaudeCode);
    let present = || {
        let mut settings = settings(true);
        settings.agents.employer = *employer.lock().unwrap();
        settings
    };
    let agent = Agent::new(&events, AgentId(1), Vec::new());
    let codex = Delegating::new(agent, &present, &employees, servers(), &|| false);
    codex.meet("Codex");
    let first = || codex.tools().0[0]["name"].clone();
    let is_refused = |tool| codex.call(tool, &json!({})).unwrap()["isError"] == true;
    assert_eq!(first(), "wait_for_task");
    assert!(
        codex
            .instructions()
            .unwrap()
            .starts_with("You are an employee")
    );
    assert!(is_refused("list_employees") && !codex.adapt());

    *employer.lock().unwrap() = AgentProgram::Codex;
    assert!(codex.adapt() && !codex.adapt());
    assert_eq!(first(), "list_employees");
    assert!(
        codex
            .instructions()
            .unwrap()
            .starts_with("You are the employer")
    );
    assert!(is_refused("wait_for_task") && !is_refused("list_employees"));
    // The end of a command does not wake it.
    assert!(codex.instructions().unwrap().contains("Stay in your turn"));
}

#[test]
fn agents_see_their_role_at_first() {
    let ways = [
        Waiting::InBackground("with no `timeout`"),
        Waiting::OnTheLine,
        Waiting::WithCalls,
    ];
    let employers = ways.map(|way| [(true, way), (false, way)]);
    let employers = employers.into_iter().flatten();
    let all = employers.map(|(is_linear, way)| (Role::Employer, is_linear, way));
    for (role, is_linear, waiting) in all.chain([(Role::Employee, true, Waiting::WithCalls)]) {
        let told = instructions(role, is_linear, waiting);
        let first = told.lines().next().unwrap();
        assert!(first.chars().count() <= SEEN_AT_FIRST, "{}", first.len());
        assert!(told.chars().count() <= 4096);
    }
}
