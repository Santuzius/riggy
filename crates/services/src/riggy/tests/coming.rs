use super::*;

#[test]
fn a_click_sends_riggy_to_sleep_and_wakes_it() {
    let Scene {
        riggy,
        store,
        view,
        server,
        ..
    } = scene(false);
    assert_eq!(view.last(), Some(true));
    let events = riggy.view_joined();
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(view.last(), Some(false));
    assert_eq!(riggy.server_state(), ServerState::Off);
    assert!(!riggy.seen(AgentProgram::ClaudeCode));
    // The settings stay.
    assert_eq!(store.settings.lock().unwrap().view.shown, View::Mascot);
    assert!(store.settings.lock().unwrap().speech.on);
    let slept = |event| matches!(event, Event::Asleep { all: true, .. });
    assert!(events.try_iter().any(slept));
    riggy.view_left();
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(view.last(), Some(true));
    assert_eq!(riggy.server_state(), ServerState::Ready);
    // A voice alone is put to sleep too.
    riggy.show(View::Off);
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(riggy.server_state(), ServerState::Off);
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(riggy.server_state(), ServerState::Ready);
    assert_eq!(riggy.settings().view.shown, View::Off);
    // If nothing is switched on, or the voice does not work, a click brings the mascot back.
    *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(riggy.settings().view.shown, View::Mascot);
}

#[test]
fn a_click_shows_a_hidden_riggy_that_has_no_voice() {
    let Scene { riggy, .. } = scene(false);
    let codex = AgentProgram::Codex;
    riggy.appear(codex);
    riggy.change_settings(|settings| settings.speech.on = false);
    riggy.show_for(codex, View::Off);
    riggy.toggle_sleep(codex);
    assert!(!riggy.is_asleep(codex));
    assert_eq!(riggy.settings().view.shown_for(codex), View::Mascot);
    riggy.toggle_sleep(codex);
    assert_eq!(riggy.existing(), [AgentProgram::ClaudeCode]);
}

#[test]
fn riggy_starts_awake_if_only_a_click_could_wake_it() {
    for (with_greeting, with_agent) in [(false, false), (true, false), (false, true)] {
        let store = Arc::new(FakeStore::default());
        {
            let mut settings = store.settings.lock().unwrap();
            settings.set_up = true;
            let start = &mut settings.start;
            (start.with_greeting, start.with_agent) = (with_greeting, with_agent);
        }
        let Scene { riggy, .. } = started(store, false, true);
        let can_be_woken = with_greeting || with_agent;
        assert_eq!(riggy.is_asleep(AgentProgram::ClaudeCode), can_be_woken);
    }
}

#[test]
fn what_the_user_switches_on_wakes_riggy() {
    let Scene { riggy, .. } = scene(false);
    let is_awake_after = |change: fn(&mut Settings)| {
        put_to_sleep(&riggy);
        riggy.change_settings(change);
        !riggy.is_asleep(AgentProgram::ClaudeCode)
    };
    assert!(!is_awake_after(|settings| settings.speech.on = false));
    assert!(is_awake_after(|settings| settings.speech.on = true));
    assert!(!is_awake_after(|settings| settings.speech.voice.tempo = 1.5));
    assert!(!is_awake_after(|settings| settings.view.shown = View::Off));
    assert!(is_awake_after(|settings| settings.view.shown = View::Mascot));
    put_to_sleep(&riggy);
    riggy.show(View::Mascot);
    assert!(!riggy.is_asleep(AgentProgram::ClaudeCode));
    put_to_sleep(&riggy);
    assert_eq!(
        riggy.say("Hi", Language::English).err(),
        Some(Silence::Asleep)
    );
}

#[test]
fn riggy_comes_with_a_greeting_and_goes_with_a_farewell() {
    let Scene { store, .. } = scene(false);
    store.settings.lock().unwrap().start.with_agent = false;
    let Scene {
        riggy,
        view,
        server,
        ..
    } = started(store, false, true);
    assert_eq!(view.last(), Some(false));
    assert_eq!(riggy.server_state(), ServerState::Off);
    let events = riggy.settings_joined();
    let say = |state, user| {
        let message = Message {
            state,
            user,
            ..message("Hi")
        };
        riggy.spoke(&codex(), message)
    };
    let working = AgentState::Working;
    assert_eq!(say(working, None), Answer::NotDelivered(None));
    assert_eq!(say(working, Some(Visit::Arrives)), Answer::Delivered);
    assert_eq!(view.last(), Some(true));
    assert_eq!(say(working, Some(Visit::Leaves)), Answer::Delivered);
    riggy.take_leave();
    assert!(
        !riggy.is_asleep(AgentProgram::Codex),
        "the agent still works"
    );
    assert_eq!(say(AgentState::Done, None), Answer::Delivered);
    riggy.take_leave();
    assert!(
        !riggy.is_asleep(AgentProgram::Codex),
        "the user still reads"
    );
    for _ in 0..3 {
        assert!(speaking(&events).is_some());
        assert!(speaking(&events).is_none());
    }
    riggy.left(codex().id);
    let end = Instant::now() + Duration::from_secs(5);
    while !riggy.sleep.lock().unwrap().all_asleep(&riggy.existing()) && Instant::now() < end {
        // It has to finish speaking first.
        riggy.take_leave();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(riggy.sleep.lock().unwrap().all_asleep(&riggy.existing()));
    assert_eq!(server.said.lock().unwrap().len(), 3);
    assert_eq!(view.last(), Some(false));
}

#[test]
fn a_late_program_sleeps_until_its_own_wake_trigger() {
    let Scene { store, .. } = scene(false);
    store.settings.lock().unwrap().start.with_agent = false;
    let Scene { riggy, .. } = started(store, false, true);
    let codex = codex();
    let open = caller(AgentProgram::OpenCode, 3);
    assert_eq!(
        riggy.spoke(&codex, message("A regular message")),
        Answer::NotDelivered(None)
    );
    let mut greeting = message("Hello");
    greeting.user = Some(Visit::Arrives);
    assert_eq!(riggy.spoke(&codex, greeting), Answer::Delivered);
    assert!(riggy.is_asleep(AgentProgram::ClaudeCode));
    assert!(riggy.is_asleep(AgentProgram::OpenCode));
    riggy.change_settings(|settings| settings.start.with_agent = true);
    riggy.spoke(
        &open,
        Message {
            state: AgentState::Done,
            ..message("Done")
        },
    );
    assert!(riggy.is_asleep(AgentProgram::OpenCode));
    assert_eq!(
        riggy.spoke(&open, message("I am working")),
        Answer::Delivered
    );
    assert_eq!(
        figures(&riggy),
        [AgentProgram::Codex, AgentProgram::OpenCode]
    );
    riggy.change_settings(|settings| settings.speech.on = false);
    riggy.change_settings(|settings| settings.speech.on = true);
    assert!(riggy.is_asleep(AgentProgram::ClaudeCode));
    put_to_sleep(&riggy);
    riggy.change_settings(|settings| settings.speech.on = false);
    riggy.change_settings(|settings| settings.speech.on = true);
    assert_eq!(
        figures(&riggy),
        [AgentProgram::Codex, AgentProgram::OpenCode]
    );
}

#[test]
fn a_farewell_from_a_sleeping_program_puts_all_riggies_away_when_work_ends() {
    let Scene { riggy, .. } = scene(false);
    riggy.change_settings(|settings| {
        settings.speech.on = false;
        settings.start.with_agent = false;
    });
    let codex = codex();
    riggy.spoke(&codex, message("Still working"));
    riggy.toggle_sleep(AgentProgram::Codex);
    riggy.spoke(
        &codex,
        Message {
            state: AgentState::Done,
            user: Some(Visit::Leaves),
            ..message("Goodbye")
        },
    );
    riggy.take_leave();
    assert!(!riggy.is_asleep(AgentProgram::ClaudeCode));
    riggy.left(codex.id);
    riggy.take_leave();
    assert!(riggy.is_asleep(AgentProgram::ClaudeCode));
}

#[test]
fn a_named_call_last_until_put_away_or_until_the_agents_session_ends() {
    let Scene { riggy, server, .. } = scene(false);
    let open = AgentProgram::OpenCode;
    riggy.show(View::Off);
    riggy.change_settings(|settings| {
        settings.agent_voices.insert(
            open,
            VoiceSettings {
                name: "ryan".into(),
                ..VoiceSettings::default()
            },
        );
    });
    riggy.appear(open);
    assert_eq!(figures(&riggy), [open]);
    assert!(riggy.existing().contains(&open));
    let played = riggy
        .say_as(open, "A named voice", Language::English)
        .unwrap();
    assert_eq!(
        played.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(server.said.lock().unwrap()[0].voice, "ryan");
    riggy.toggle_sleep(open);
    assert_eq!(riggy.existing(), [AgentProgram::ClaudeCode]);
    assert!(figures(&riggy).is_empty());
    riggy.try_as(open, Some(AgentState::Plan));
    let state = |riggy: &Riggy| {
        riggy
            .sessions
            .lock()
            .unwrap()
            .programs()
            .into_iter()
            .find(|present| present.session.name == open.name())
            .unwrap()
            .session
            .state
    };
    riggy.spoke(&codex(), message("I should leave the trial alone"));
    assert_eq!(state(&riggy), AgentState::Plan);
    let open_caller = caller(open, 3);
    riggy.spoke(&open_caller, message("I have my own session now"));
    assert_eq!(state(&riggy), AgentState::Working);
    riggy.left(open_caller.id);
    assert!(!riggy.existing().contains(&open));
}

#[test]
fn antigravity_adds_and_takes_away_its_own_mascot() {
    let Scene { riggy, .. } = scene(false);
    riggy.change_settings(|settings| settings.speech.on = false);
    let agent = caller(AgentProgram::Antigravity, 4);
    riggy.spoke(&agent, message("Working in Antigravity"));
    assert_eq!(figures(&riggy), [AgentProgram::Antigravity]);
    riggy.left(agent.id);
    assert!(riggy.existing().is_empty());
}

#[test]
fn every_riggy_goes_with_its_agent_and_a_click_brings_one_without() {
    let Scene { store, .. } = scene(false);
    let Scene {
        riggy,
        view,
        server,
        ..
    } = started(store, false, true);
    let first = AgentProgram::ClaudeCode;
    assert!(riggy.existing().is_empty());
    for program in AgentProgram::ALL {
        let agent = caller(program, 5);
        riggy.spoke(&agent, message("Working"));
        assert_eq!(figures(&riggy), [program]);
        riggy.left(agent.id);
        assert!(riggy.existing().is_empty() && figures(&riggy).is_empty());
        assert_eq!(view.last(), Some(false));
        // The next agent does not have to wait for the voice.
        assert_eq!(server.state(), ServerState::Ready);
    }
    riggy.toggle_sleep(first);
    assert_eq!(figures(&riggy), [first]);
    riggy.toggle_sleep(first);
    assert!(riggy.existing().is_empty());
    riggy.toggle_sleep(first);
    riggy.spoke(&codex(), message("I am here now"));
    assert_eq!(figures(&riggy), [AgentProgram::Codex]);
    riggy.left(codex().id);
    // An agent without a Riggy of its own borrows the first.
    let other = Caller {
        name: "Another agent".into(),
        ..caller(first, 6)
    };
    riggy.spoke(&other, message("Working"));
    assert_eq!(figures(&riggy), [first]);
    riggy.left(other.id);
    assert!(riggy.existing().is_empty());
}

#[test]
fn a_named_appearance_can_share_the_desktop_with_an_unnamed_trial() {
    let Scene { riggy, .. } = scene(false);
    riggy.try_out(Some(AgentState::Plan));
    riggy.appear(AgentProgram::Codex);
    assert_eq!(
        figures(&riggy),
        [AgentProgram::ClaudeCode, AgentProgram::Codex]
    );
    let programs = riggy.sessions.lock().unwrap().programs();
    assert_eq!(programs.len(), 1);
    assert!(programs[0].preview);
    assert_eq!(programs[0].session.state, AgentState::Plan);
}
