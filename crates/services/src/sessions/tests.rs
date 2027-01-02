use riggy_domain::agent::PageReason;

use super::*;

impl Sessions {
    /// The session Riggy itself shows; none while it is idle.
    fn shown(&self) -> Option<AgentSession> {
        let active = self.present().filter(|present| !present.known);
        active.map(|present| present.session)
    }
}

fn message(state: AgentState) -> Message {
    Message {
        text: format!("I am at {state}"),
        language: Language::English,
        state,
        user: None,
    }
}

/// An agent whose program has a number of its own.
fn agent(id: u64, name: &str) -> Caller {
    Caller {
        id: AgentId(id),
        name: name.into(),
        ancestors: vec![100 + id as u32, 7],
    }
}

/// A server with the browser tools, started by these programs.
fn browser(id: u64, name: &str, ancestors: &[u32]) -> Caller {
    Caller {
        ancestors: ancestors.into(),
        ..agent(id, name)
    }
}

fn page(reason: PageReason) -> Page {
    Page {
        url: "https://example.org".into(),
        reason,
        text: "Look at this".into(),
        language: Language::English,
    }
}

#[test]
fn a_page_belongs_to_the_agent_started_by_the_same_program() {
    let mut sessions = Sessions::default();
    let name = "Claude Code";
    sessions.spoke(&agent(1, name), &message(AgentState::Working));
    sessions.spoke(&agent(2, name), &message(AgentState::Working));
    // A shell lies between the agent and its server.
    let browser = browser(3, name, &[50, 101, 7]);
    assert_eq!(
        sessions.showed(&browser, &page(PageReason::SignIn)),
        AgentId(1)
    );
    let shown = sessions.shown().unwrap();
    assert_eq!((shown.id, shown.state), (AgentId(1), AgentState::Question));
    assert_eq!(shown.text, "Look at this");
    assert_eq!(sessions.agents.len(), 2);
    // The agent stays when its server goes.
    sessions.left(browser.id);
    assert_eq!(sessions.agents.len(), 2);
}

#[test]
fn a_result_leaves_the_state_as_it_is() {
    let mut sessions = Sessions::default();
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
    let browser = browser(2, "Codex", &[101]);
    std::thread::sleep(Duration::from_millis(2));
    let before = Instant::now();
    sessions.showed(&browser, &page(PageReason::Result));
    assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
    let said = sessions.last_said(&browser).unwrap();
    assert_eq!(said.state, AgentState::Done);
    assert!(said.ago > before.elapsed());
    sessions.showed(&browser, &page(PageReason::SignIn));
    let said = sessions.last_said(&browser).unwrap();
    assert_eq!(said.state, AgentState::Question);
    assert!(said.ago <= before.elapsed());
}

#[test]
fn an_agent_that_only_browses_gets_a_session_until_it_speaks() {
    let mut sessions = Sessions::default();
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Working));
    let browser = browser(2, "Claude Code", &[103, 7]);
    for _ in 0..2 {
        let shown = sessions.showed(&browser, &page(PageReason::Check));
        assert_eq!(shown, AgentId(2));
    }
    assert_eq!(sessions.agents.len(), 2);
    assert_eq!(sessions.last_said(&self::browser(4, "Zed", &[101])), None);
    sessions.spoke(&agent(3, "Claude Code"), &message(AgentState::Working));
    assert_eq!(sessions.shown().unwrap().id, AgentId(3));
    assert_eq!(sessions.agents.len(), 2);
}

#[test]
fn an_employee_is_shown_at_its_task() {
    let mut sessions = Sessions::default();
    sessions.spoke(&agent(1, "Claude Code"), &message(AgentState::Working));
    // It has not spoken yet, and then it does through another server.
    let server = browser(2, "OpenCode", &[103]);
    sessions.helped(&server, AgentState::Working, "Task 1");
    let note = |sessions: &Sessions| sessions.present().unwrap().note.map(|note| note.text);
    assert_eq!(note(&sessions).unwrap(), "Task 1");
    assert_eq!(sessions.shown().unwrap().text, "");
    assert_eq!(sessions.programs().len(), 2);
    sessions.spoke(&agent(3, "OpenCode"), &message(AgentState::Waiting));
    assert_eq!(sessions.agents.len(), 2);
    assert_eq!(note(&sessions), None);
    let said = sessions.present().unwrap();
    let server = browser(2, "OpenCode", &[103]);
    sessions.helped(&server, AgentState::Working, "Task 2");
    // What it has said stays there.
    let shown = sessions.present().unwrap();
    assert_eq!(shown.message, said.message);
    assert_eq!(shown.session.text, said.session.text);
    assert_eq!(shown.session.state, AgentState::Working);
    assert_eq!(note(&sessions).unwrap(), "Task 2");
}

#[test]
fn the_agent_that_spoke_last_is_shown() {
    let (claude, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let mut sessions = Sessions::default();
    assert_eq!(sessions.shown(), None);
    sessions.spoke(&claude, &message(AgentState::Working));
    sessions.spoke(&codex, &message(AgentState::Plan));
    assert_eq!(sessions.shown().unwrap().name, "Codex");
    sessions.spoke(&claude, &message(AgentState::Question));
    assert_eq!(sessions.shown().unwrap().state, AgentState::Question);
    sessions.left(AgentId(1));
    assert_eq!(sessions.shown().unwrap().name, "Codex");
}

#[test]
fn programs_keep_their_own_state_and_bubble() {
    let mut sessions = Sessions::default();
    let claude = agent(1, "Claude Code");
    let codex = agent(2, "Codex");
    sessions.spoke(&claude, &message(AgentState::Working));
    let first = sessions.present().unwrap();
    sessions.spoke(&codex, &message(AgentState::Working));
    let second = sessions.present().unwrap();
    assert_eq!(sessions.programs(), [second.clone(), first.clone()]);
    sessions.dismiss(&Spoken {
        agent: Some(claude.id),
        text: first.session.text.clone(),
    });
    let known = Present {
        known: true,
        ..first
    };
    assert_eq!(sessions.programs(), [second.clone(), known.clone()]);
    // Repeating even identical words renews only that program's bubble.
    sessions.repeat(None).unwrap();
    let repeated = sessions.present().unwrap();
    assert_ne!(second.message, repeated.message);
    assert_eq!(sessions.programs(), [repeated.clone(), known.clone()]);
    sessions.spoke(&agent(3, "Codex"), &message(AgentState::Plan));
    assert_eq!(
        sessions.programs(),
        [sessions.present().unwrap(), known.clone()]
    );
    sessions.left(AgentId(3));
    assert_eq!(sessions.programs(), [repeated.clone(), known]);
    sessions.left(claude.id);
    assert_eq!(sessions.programs(), [repeated]);
    sessions.left(codex.id);
    assert!(sessions.programs().is_empty());
}

#[test]
fn what_needs_the_user_is_shown_for_a_while() {
    let (claude, codex) = (agent(1, "Claude Code"), agent(2, "Codex"));
    let mut sessions = Sessions::default();
    /// As if this time had passed since the last message.
    fn wait(sessions: &mut Sessions, time: Duration) {
        let known = sessions.agents.last_mut().unwrap();
        known.seen = Instant::now().checked_sub(time);
        sessions.let_rest();
    }
    for (state, passes) in [
        (AgentState::Working, false),
        (AgentState::Waiting, false),
        (AgentState::Plan, true),
        (AgentState::Question, true),
        (AgentState::Done, true),
    ] {
        sessions.spoke(&claude, &message(state));
        wait(&mut sessions, SHOWN / 2);
        assert_eq!(sessions.shown().unwrap().state, state);
        wait(&mut sessions, SHOWN);
        let present = sessions.present().unwrap();
        assert_eq!((present.session.state, present.known), (state, passes));
    }
    // Its tabs still depend on what it has said.
    let said = sessions.last_said(&browser(3, "Claude Code", &[101]));
    assert_eq!(said.unwrap().state, AgentState::Done);
    // Another agent that still works comes back into view.
    sessions.spoke(&codex, &message(AgentState::Working));
    sessions.spoke(&claude, &message(AgentState::Question));
    assert_eq!(sessions.shown().unwrap().name, "Claude Code");
    wait(&mut sessions, SHOWN);
    assert_eq!(sessions.shown().unwrap().name, "Codex");
    assert_eq!(sessions.agents.len(), 2);
    sessions.spoke(&claude, &message(AgentState::Working));
    assert_eq!(sessions.shown().unwrap().name, "Claude Code");
}

#[test]
fn what_was_seen_is_not_shown_again_at_another_place() {
    let mut sessions = Sessions::default();
    let known = |sessions: &Sessions| sessions.present().unwrap().known;
    for state in AgentState::ALL {
        // It came while Riggy was hidden, however long ago.
        sessions.spoke(&agent(1, "Codex"), &message(state));
        sessions.let_rest();
        assert!(!known(&sessions));
        sessions.appear(|_| true);
        assert!(!known(&sessions));
        sessions.appear(|_| true);
        assert!(known(&sessions));
    }
    // An agent that still works stays in view, also with a message that is known.
    sessions.spoke(&agent(2, "Zed"), &message(AgentState::Question));
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Waiting));
    sessions.see(|_| true);
    sessions.appear(|_| true);
    assert_eq!(sessions.present().unwrap().session.name, "Codex");
}

#[test]
fn a_trial_lasts_until_an_agent_speaks() {
    let mut sessions = Sessions::default();
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Working));
    sessions.try_out(Some(AgentState::Plan));
    assert_eq!(sessions.shown().unwrap().state, AgentState::Plan);
    sessions.try_out(None);
    assert_eq!(sessions.shown(), None);
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
    assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
}

#[test]
fn the_last_message_can_be_repeated_even_if_its_agent_has_left() {
    let mut sessions = Sessions::default();
    assert_eq!(sessions.repeat(None), None);
    sessions.spoke(&agent(1, "Zed"), &message(AgentState::Working));
    sessions.spoke(&agent(2, "Codex"), &message(AgentState::Question));
    let said = sessions.agents[1].said;
    // The user has seen it, so Riggy shows the other agent, and then something they try out.
    for _ in 0..2 {
        sessions.see(|_| true);
        sessions.appear(|_| true);
    }
    assert_eq!(sessions.present().unwrap().session.name, "Zed");
    sessions.try_out(Some(AgentState::Plan));
    let last = sessions.repeat(None).unwrap();
    assert_eq!(last.session.text, "I am at question");
    assert_eq!(sessions.shown(), Some(last.session.clone()));
    assert_eq!(sessions.agents[1].said, said);
    sessions.left(AgentId(2));
    assert_eq!(sessions.present().unwrap().session.name, "Zed");
    assert_eq!(sessions.repeat(None), Some(last.clone()));
    assert_eq!(sessions.shown(), Some(last.session));
    assert!(sessions.programs()[0].preview);
    assert_eq!(sessions.agents.len(), 1);
}

#[test]
fn each_riggy_can_repeat_its_own_agent() {
    let mut sessions = Sessions::default();
    sessions.spoke(&agent(1, "Zed"), &message(AgentState::Working));
    sessions.spoke(&agent(2, "Codex"), &message(AgentState::Question));
    sessions.spoke(&agent(2, "Codex"), &message(AgentState::Done));
    let mut text = |program| Some(sessions.repeat(program)?.session.text);
    assert_eq!(text(Some(AgentProgram::OpenCode)), None);
    // The first Riggy speaks for every agent without one of its own.
    let first = text(Some(AgentProgram::ClaudeCode));
    assert_eq!(first.as_deref(), Some("I am at working"));
    let codex = text(Some(AgentProgram::Codex));
    assert_eq!(codex.as_deref(), Some("I am at done"));
    assert_eq!(text(None), codex);
}

#[test]
fn an_agent_that_falls_silent_does_not_work_for_ever() {
    let mut sessions = Sessions::default();
    assert!(sessions.are_quiet(SHOWN));
    sessions.spoke(&agent(1, "Codex"), &message(AgentState::Done));
    assert!(sessions.are_quiet(Duration::ZERO) && !sessions.are_quiet(SHOWN));
    sessions.spoke(&agent(2, "Zed"), &message(AgentState::Waiting));
    assert!(sessions.is_at_work(AgentId(2)) && !sessions.is_at_work(AgentId(1)));
    assert!(!sessions.are_quiet(Duration::ZERO));
    let Some(long_ago) = Instant::now().checked_sub(AT_WORK) else {
        return;
    };
    sessions.agents[1].said = long_ago;
    assert!(sessions.are_quiet(Duration::ZERO));
}

#[test]
fn one_of_the_riggies_in_use_stands_in_until_an_agent_speaks() {
    let mut agents = AgentSettings::default();
    let mut sessions = Sessions::default();
    assert_eq!(sessions.stand_in(&agents), Some(AgentProgram::HOST));
    assert_eq!(sessions.stand_in(&agents), None);
    assert_eq!(sessions.relieve(&agents), None);

    agents.used = [AgentProgram::Codex, AgentProgram::OpenCode].into();
    let relief = (AgentProgram::HOST, AgentProgram::Codex);
    assert_eq!(sessions.relieve(&agents), Some(relief));
    assert_eq!(sessions.existing(), [AgentProgram::Codex]);
    sessions.spoke(&agent(1, "OpenCode"), &message(AgentState::Working));
    assert_eq!(sessions.existing(), [AgentProgram::OpenCode]);
}
