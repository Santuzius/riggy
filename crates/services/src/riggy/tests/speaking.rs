use super::*;

#[test]
fn other_programs_are_quiet_until_the_last_text_has_been_spoken() {
    let scene = scene(true);
    let quiet = Settings::default().speech.dimming();
    let wishes = |count: usize| {
        while scene.others.0.lock().unwrap().len() < count {
            std::thread::sleep(Duration::from_millis(5));
        }
        scene.others.0.lock().unwrap().clone()
    };
    let events = scene.riggy.view_joined();
    scene.riggy.spoke(&codex(), message("First"));
    scene.riggy.spoke(&codex(), message("Second"));
    for count in 1..=2 {
        assert_eq!(wishes(count), vec![quiet; count]);
        let text = std::iter::repeat_with(|| speaking(&events))
            .flatten()
            .next();
        scene.riggy.dismiss(&text.unwrap());
    }
    assert_eq!(wishes(3), [quiet, quiet, None]);
    scene.riggy.change_settings(|s| s.speech.dim_others = false);
    scene.riggy.spoke(&codex(), message("Third"));
    assert_eq!(wishes(4)[3], None);
}

#[test]
fn texts_are_written_out_and_spoken_one_after_the_other() {
    let Scene { riggy, server, .. } = scene(false);
    let events = riggy.view_joined();
    assert_eq!(
        riggy.spoke(&codex(), message("`GIF` v1.0")),
        Answer::Delivered
    );
    let played = riggy.say("Second", Language::German).unwrap();
    assert!(played.recv_timeout(Duration::from_secs(5)).is_err());

    let first = speaking(&events).unwrap();
    assert_eq!(
        (first.agent, first.text.as_str()),
        (Some(AgentId(1)), "`GIF` v1.0")
    );
    assert_eq!(speaking(&events), None);
    assert_eq!(speaking(&events).unwrap().agent, None);
    let said: Vec<String> = server
        .said
        .lock()
        .unwrap()
        .iter()
        .map(|u| u.text.clone())
        .collect();
    assert_eq!(said, ["jiff version one point zero.", "Second."]);
}

#[test]
fn speech_uses_the_users_voice_and_effect_for_each_program() {
    let Scene {
        riggy,
        server,
        deliveries,
        ..
    } = scene(false);
    let claude = VoiceSettings {
        name: "ryan".into(),
        tempo: 1.5,
        effect: VoiceEffect::Tinny,
        ..VoiceSettings::default()
    };
    let codex_voice = VoiceSettings {
        name: "aiden".into(),
        tempo: 1.1,
        effect: VoiceEffect::Radio,
        ..VoiceSettings::default()
    };
    riggy.change_settings(|settings| {
        settings
            .agent_voices
            .insert(AgentProgram::ClaudeCode, claude.clone());
        settings
            .agent_voices
            .insert(AgentProgram::Codex, codex_voice.clone());
    });
    let claude_caller = Caller {
        id: AgentId(2),
        name: AgentProgram::ClaudeCode.name().into(),
        ancestors: vec![200],
    };
    assert_eq!(
        riggy.spoke(&claude_caller, message("First")),
        Answer::Delivered
    );
    assert_eq!(riggy.spoke(&codex(), message("Second")), Answer::Delivered);
    assert_eq!(
        riggy
            .repeat(None)
            .unwrap()
            .recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    riggy
        .listen(AgentProgram::ClaudeCode, "Sample", Language::English)
        .unwrap();
    assert_eq!(
        riggy
            .say("From the user", Language::English)
            .unwrap()
            .recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    let utterances = server.said.lock().unwrap();
    let voices: Vec<_> = utterances.iter().map(|u| u.voice.as_str()).collect();
    assert_eq!(voices, ["ryan", "aiden", "aiden", "ryan", "serena"]);
    assert_eq!(
        *deliveries.lock().unwrap(),
        [
            claude.delivery(),
            codex_voice.delivery(),
            codex_voice.delivery(),
            claude.delivery(),
            VoiceSettings::default().delivery(),
        ]
    );
}

#[test]
fn speech_keeps_its_program_even_when_the_agent_leaves() {
    let Scene { riggy, .. } = scene(true);
    let events = riggy.view_joined();
    let claude = Caller {
        id: AgentId(2),
        name: "Claude Code".into(),
        ancestors: vec![200],
    };
    let next = || events.recv_timeout(Duration::from_secs(5)).unwrap();
    riggy.spoke(&codex(), message("First"));
    riggy.spoke(&claude, message("Second"));
    let start = |name: &str| loop {
        match next() {
            Event::Speaking {
                program,
                spoken,
                already_playing: false,
            } => {
                assert_eq!(program.as_deref(), Some(name));
                return spoken.unwrap();
            }
            Event::Loudness { .. } => panic!("a measurement came outside its text"),
            _ => {}
        }
    };
    let end = |name: &str, text: &Spoken| {
        riggy.dismiss(text);
        let mut heard = false;
        loop {
            match next() {
                Event::Loudness { program, moment } => {
                    assert_eq!(program.as_deref(), Some(name));
                    assert_eq!(moment.level, 0.5);
                    heard = true;
                }
                Event::Speaking {
                    program,
                    spoken,
                    already_playing: false,
                } => {
                    assert!(heard && spoken.is_none());
                    assert_eq!(program.as_deref(), Some(name));
                    break;
                }
                _ => {}
            }
        }
    };
    let first = start("Codex");
    assert_eq!(first.text, "First");
    // Another watcher joins while the second text is still waiting.
    let late = riggy.settings_joined();
    let shown = late
        .try_iter()
        .find_map(|event| match event {
            Event::Shown(programs) => Some(programs),
            _ => None,
        })
        .unwrap();
    assert_eq!(shown.len(), 2);
    assert_eq!(shown[0].session.text, "Second");
    assert_eq!(shown[1].session.text, "First");
    assert!(
        late.try_iter()
            .any(|event| matches!(event, Event::Speaking {
        already_playing: true, spoken: Some(ref spoken), ..
    } if spoken == &first))
    );
    riggy.left(codex().id);
    end("Codex", &first);
    let second = start("Claude Code");
    assert_eq!(second.text, "Second");
    end("Claude Code", &second);
}

#[test]
fn switching_speech_off_silences_everything_at_once() {
    let Scene {
        riggy,
        store,
        server,
        ..
    } = scene(true);
    let events = riggy.view_joined();
    riggy.spoke(&codex(), message("First"));
    riggy.spoke(&codex(), message("Second"));
    assert!(speaking(&events).is_some());
    riggy.change_settings(|settings| settings.speech.on = false);
    assert_eq!(speaking(&events), None);

    assert!(!store.settings.lock().unwrap().speech.on);
    assert_eq!(server.said.lock().unwrap().len(), 1);
    let mut third = message("Third");
    third.state = AgentState::Done;
    riggy.spoke(&codex(), third);
    assert_eq!(riggy.present().unwrap().state, AgentState::Done);
}

#[test]
fn a_closed_bubble_ends_its_text_and_leaves_the_others() {
    let Scene { riggy, server, .. } = scene(true);
    let events = riggy.view_joined();
    let other = Caller {
        id: AgentId(2),
        ..codex()
    };
    riggy.spoke(&codex(), message("First"));
    riggy.spoke(&other, message("Second"));
    riggy.spoke(&codex(), message("Third"));
    let first = speaking(&events).unwrap();
    // The third one still waits.
    let third = Spoken {
        text: "Third".into(),
        ..first.clone()
    };
    riggy.dismiss(&third);
    let shown = events.try_iter().filter_map(|event| match event {
        Event::Shown(present) => present.into_iter().next(),
        _ => None,
    });
    let last = shown.last().unwrap();
    assert_eq!((last.session.text.as_str(), last.known), ("Third", true));
    riggy.dismiss(&first);
    assert_eq!(speaking(&events), None);
    let second = speaking(&events).unwrap();
    assert_eq!(second.text, "Second");
    riggy.dismiss(&second);
    assert_eq!(speaking(&events), None);
    riggy.say("The end", Language::English).unwrap();
    let end = speaking(&events).unwrap();
    assert_eq!(end.text, "The end");
    // The server is asked right after that is told, so only the end of the text shows that it was.
    riggy.dismiss(&end);
    assert_eq!(speaking(&events), None);
    assert_eq!(server.said.lock().unwrap().len(), 3);
}

#[test]
fn the_user_hears_why_nothing_is_spoken() {
    let Scene { riggy, server, .. } = scene(false);
    let silence = |text: &str| riggy.say(text, Language::English).unwrap_err().to_string();
    assert_eq!(silence("🎉"), "There is no word in the text.");
    *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
    assert_eq!(silence("Hi"), "Riggy has no voice: the model is missing.");
    riggy.change_settings(|settings| settings.speech.on = false);
    assert_eq!(silence("Hi"), "Speech is switched off.");
}

#[test]
fn the_last_message_is_spoken_and_shown_again() {
    let Scene { riggy, server, .. } = scene(false);
    assert_eq!(riggy.repeat(None).unwrap_err(), Silence::NothingYet);
    let message = Message {
        language: Language::German,
        state: AgentState::Question,
        ..message("Hallo")
    };
    riggy.spoke(&codex(), message);
    // What the user has Riggy say is no message of an agent.
    let played = riggy.say("Hi", Language::English).unwrap();
    assert!(played.recv().is_err());
    let events = riggy.view_joined();
    assert!(riggy.repeat(None).unwrap().recv().is_err());
    let said = server.said.lock().unwrap().last().cloned().unwrap();
    assert_eq!(
        (said.text.as_str(), said.language),
        ("Hallo.", Language::German)
    );
    let shown = |events: &Receiver<Event>| {
        let shown = events.try_iter().filter_map(|event| match event {
            Event::Shown(programs) => programs
                .first()
                .map(|present| (present.session.state, present.known)),
            _ => None,
        });
        shown.last()
    };
    assert_eq!(shown(&events), Some((AgentState::Question, false)));
    // Without a voice it can still be read.
    riggy.change_settings(|settings| settings.speech.on = false);
    events.try_iter().for_each(drop);
    assert!(riggy.repeat(None).is_ok());
    assert_eq!(shown(&events), Some((AgentState::Question, false)));
    riggy.show(View::Off);
    assert_eq!(riggy.repeat(None).unwrap_err(), Silence::Off);
    put_to_sleep(&riggy);
    assert_eq!(riggy.repeat(None).unwrap_err(), Silence::Asleep);
}

#[test]
fn an_agent_hears_whether_the_user_gets_its_text() {
    let Scene { riggy, server, .. } = scene(false);
    let answer = |text: &str| riggy.spoke(&codex(), message(text));
    let choose = |shown, bubbles| {
        riggy.show(shown);
        riggy.change_settings(|settings| settings.view.mascot.bubbles = bubbles);
    };
    let wordless = Answer::NotDelivered(Some("There is no word in the text.".into()));
    // Heard.
    choose(View::Off, Bubbles::Never);
    assert_eq!(answer("Hi"), Answer::Delivered);
    assert_eq!(answer("🎉"), wordless);
    // Read, also where the view still starts.
    choose(View::Mascot, Bubbles::WithoutVoice);
    assert_eq!(answer("🎉"), wordless);
    *server.state.lock().unwrap() = ServerState::Failed("the model is missing".into());
    assert_eq!(answer("Hi"), Answer::Delivered);
    riggy.change_settings(|settings| settings.speech.on = false);
    assert_eq!(answer("Hi"), Answer::Delivered);
    // Neither.
    choose(View::Mascot, Bubbles::Never);
    assert_eq!(answer("Hi"), Answer::NotDelivered(None));
    choose(View::Off, Bubbles::Always);
    assert_eq!(answer("Hi"), Answer::NotDelivered(None));
}

#[test]
fn nobody_reads_what_a_crashed_view_would_show() {
    let Scene { riggy, .. } = scene(false);
    riggy.change_settings(|settings| settings.speech.on = false);
    let _events = riggy.view_joined();
    let long_ago = Instant::now().checked_sub(VIEW_START);
    *riggy.view_asked.lock().unwrap() = long_ago;
    assert_eq!(riggy.spoke(&codex(), message("Hi")), Answer::Delivered);
    riggy.view_left();
    let answer = riggy.spoke(&codex(), message("Hi"));
    assert_eq!(answer, Answer::NotDelivered(None));
}

#[test]
fn a_tray_click_silences_only_its_program_and_the_other_queue_keeps_playing() {
    let Scene { riggy, server, .. } = scene(true);
    let first = caller(AgentProgram::ClaudeCode, 2);
    let second = codex();
    let events = riggy.view_joined();
    riggy.spoke(&second, message("Codex is speaking"));
    assert_eq!(speaking(&events).unwrap().agent, Some(second.id));
    riggy.spoke(&second, message("Codex is queued"));
    riggy.spoke(&first, message("Claude is queued"));
    riggy.toggle_sleep(AgentProgram::Codex);
    assert_eq!(speaking(&events), None);
    let claude = speaking(&events).unwrap();
    assert_eq!(claude.agent, Some(first.id));
    assert_eq!(figures(&riggy), [AgentProgram::ClaudeCode]);
    assert_eq!(riggy.server_state(), ServerState::Ready);
    riggy.change_settings(|settings| settings.start.with_agent = false);
    assert_eq!(
        riggy.spoke(&second, message("Codex stays asleep")),
        Answer::NotDelivered(None)
    );
    let unscoped = riggy.say("From the user", Language::English).unwrap();
    riggy.dismiss(&claude);
    assert_eq!(speaking(&events), None);
    assert_eq!(speaking(&events).unwrap().agent, None);
    riggy.toggle_sleep(AgentProgram::ClaudeCode);
    assert_eq!(speaking(&events), None);
    assert_eq!(
        unscoped.recv_timeout(Duration::from_secs(5)),
        Err(mpsc::RecvTimeoutError::Disconnected)
    );
    assert_eq!(riggy.server_state(), ServerState::Off);
    assert_eq!(
        server
            .said
            .lock()
            .unwrap()
            .iter()
            .map(|u| u.text.as_str())
            .collect::<Vec<_>>(),
        ["Codex is speaking.", "Claude is queued.", "From the user."]
    );
    riggy.toggle_sleep(AgentProgram::Codex);
    assert_eq!(figures(&riggy), [AgentProgram::Codex]);
    assert!(riggy.is_asleep(AgentProgram::ClaudeCode));
    assert_eq!(riggy.server_state(), ServerState::Ready);
}

#[test]
fn a_changed_word_counts_and_everyone_hears_of_it() {
    let Scene { riggy, server, .. } = scene(false);
    let events = riggy.settings_joined();
    riggy.change_word(&WordChange {
        language: Language::English,
        written: "nginx".into(),
        spoken: Some("engine X".into()),
    });
    let words = events.try_iter().filter_map(|event| match event {
        Event::Words(words) => Some(words),
        _ => None,
    });
    assert_eq!(words.last().unwrap()[&Language::English].len(), 2);
    let played = riggy.say("nginx", Language::English).unwrap();
    let _ = played.recv_timeout(Duration::from_secs(5));
    assert_eq!(server.said.lock().unwrap()[0].text, "engine X.");
}

#[test]
fn each_voice_model_speaks_with_its_own_words() {
    let Scene {
        riggy,
        server,
        store,
        ..
    } = scene(false);
    let words = |sound: &str| {
        let words = BTreeMap::from([("NixOS".to_string(), sound.to_string())]);
        Words::from([(Language::English, words)])
    };
    *store.words[VoiceModel::Small as usize].lock().unwrap() = words("Nix O S");
    *store.default_words[VoiceModel::Large as usize]
        .lock()
        .unwrap() = words("Nix-OS");
    let events = riggy.view_joined();
    for model in [VoiceModel::Large, VoiceModel::Small] {
        riggy.change_settings(|settings| settings.speech.model = model);
        let played = riggy.say("NixOS", Language::English).unwrap();
        let _ = played.recv_timeout(Duration::from_secs(5));
    }
    let said = server.said.lock().unwrap();
    let texts: Vec<&str> = said.iter().map(|said| said.text.as_str()).collect();
    assert_eq!(texts, ["Nix-OS.", "Nix O S."]);
    // The settings show the list of the new model.
    let told = events.try_iter().filter_map(|event| match event {
        Event::Words(words) => Some(words),
        _ => None,
    });
    assert_eq!(told.last(), Some(words("Nix O S")));
}

#[test]
fn the_default_words_count_unless_they_are_off() {
    let Scene {
        riggy,
        server,
        store,
        ..
    } = scene(false);
    let words = BTreeMap::from([("Geizhals".to_string(), "Gaizehals".to_string())]);
    *store.default_words[0].lock().unwrap() = Words::from([(Language::English, words)]);
    for is_on in [true, false] {
        riggy.change_settings(|settings| settings.speech.default_words = is_on);
        let played = riggy.say("Geizhals", Language::English).unwrap();
        let _ = played.recv_timeout(Duration::from_secs(5));
    }
    let said = server.said.lock().unwrap();
    let texts: Vec<&str> = said.iter().map(|said| said.text.as_str()).collect();
    assert_eq!(texts, ["Gaizehals.", "Geizhals."]);
}
