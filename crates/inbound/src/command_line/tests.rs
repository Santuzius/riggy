use super::*;

fn parsed(line: &str) -> Result<Invocation, String> {
    invocation(line.split(' ').map(str::to_owned))
}

#[test]
fn the_name_of_the_program_or_a_command_chooses_the_mcp_server() {
    assert_eq!(
        parsed("/usr/bin/riggy"),
        Ok(Invocation::Core { asleep: false })
    );
    assert_eq!(
        parsed("riggy --asleep"),
        Ok(Invocation::Core { asleep: true })
    );
    for (server, name, command) in [
        (McpServer::Speaking, Some("riggy-mcp"), "riggy mcp"),
        (
            McpServer::Browsing,
            Some("riggy-browser"),
            "riggy mcp browser",
        ),
        (McpServer::Searching, None, "riggy mcp search"),
        (McpServer::Library, None, "riggy mcp library"),
        (McpServer::Delegating, None, "riggy mcp agents"),
        (McpServer::Desktop, None, "riggy mcp desktop"),
    ] {
        assert!(USAGE.contains(&format!("\n  {command} --help ")));
        let old = name.map(|name| format!("/usr/bin/{name}"));
        for line in old.into_iter().chain([command.into()]) {
            assert_eq!(parsed(&line), Ok(Invocation::Mcp(server)));
            let help = format!("{line} --help");
            assert_eq!(parsed(&help), Ok(Invocation::McpHelp(server)));
        }
    }
    assert!(parsed("riggy mcp dance").is_err());
    assert_eq!(parsed("riggy --help"), Ok(Invocation::Help));
    assert!(parsed("riggy dance").is_err());
}

#[test]
fn wait_takes_the_name_of_an_agent() {
    let claude = Ok(Invocation::WaitForReports("Claude Code".into()));
    assert_eq!(parsed("riggy wait for reports as claude code"), claude);
    let quoted = ["riggy", "wait", "for", "reports", "as", "Claude Code"].map(str::to_owned);
    assert_eq!(invocation(quoted), claude);
    let second = ["riggy", "wait", "for", "tasks", "as", "Codex 2"].map(str::to_owned);
    let tasks = Ok(Invocation::WaitForTasks("Codex 2".into()));
    assert_eq!(invocation(second), tasks);
    for wrong in [
        "riggy wait",
        "riggy wait for tasks",
        "riggy wait Codex",
        "riggy wait for",
        "riggy wait for Codex",
        "riggy wait for reports",
        "riggy wait for reports as me",
    ] {
        assert!(parsed(wrong).is_err());
    }
}

#[test]
fn search_takes_words_and_a_language() {
    let searched = |line: &str| match parsed(line) {
        Ok(Invocation::Search(query)) => (query.words, query.language),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        searched("riggy search heat pump"),
        ("heat pump".into(), None)
    );
    assert_eq!(
        searched("riggy search Wärmepumpe in German"),
        ("Wärmepumpe".into(), Some("de".into()))
    );
    let Ok(Invocation::Search(query)) = parsed("riggy search heat pump in German through VPN")
    else {
        panic!("it is a search");
    };
    assert!(query.through_vpn);
    assert_eq!(
        (query.words.as_str(), query.language.as_deref()),
        ("heat pump", Some("de"))
    );
    let Ok(Invocation::Search(query)) = parsed("riggy search scientific heat pump in German")
    else {
        panic!("it is a search");
    };
    assert!(query.scientific);
    assert_eq!(query.words, "heat pump");
    assert!(parsed("riggy search through VPN").is_err());
    assert!(parsed("riggy search").is_err());
    assert!(parsed("riggy search in German").is_err());
}

#[test]
fn browse_takes_one_address_or_none() {
    assert_eq!(parsed("riggy browse"), Ok(Invocation::Browse(None)));
    assert_eq!(
        parsed("riggy browse example.org"),
        Ok(Invocation::Browse(Some("example.org".into())))
    );
    assert!(parsed("riggy browse a.org b.org").is_err());
    assert!(parsed("riggy browse --help").is_err());
}

#[test]
fn say_joins_the_words_and_takes_a_language() {
    let said = |text: &str, language| {
        Ok(Invocation::Say {
            agent: None,
            text: text.into(),
            language,
        })
    };
    assert_eq!(
        parsed("riggy say --language German Hallo Welt"),
        said("Hallo Welt", Language::German)
    );
    assert_eq!(parsed("riggy say Hello"), said("Hello", Language::English));
    assert!(parsed("riggy say").is_err());
    assert!(parsed("riggy say -l tlh Hi").is_err());
}

#[test]
fn the_language_can_follow_the_text() {
    let said = |args: &[&str]| {
        let args = ["riggy"].iter().chain(args).map(|arg| arg.to_string());
        match invocation(args) {
            Ok(Invocation::Say {
                agent: None,
                text,
                language,
            }) => (text, language),
            other => panic!("{other:?}"),
        }
    };
    let expected = |text: &str, language| (text.to_string(), language);
    let (english, german) = (Language::English, Language::German);
    assert_eq!(
        said(&["say", "Hallo", "in", "German"]),
        expected("Hallo", german)
    );
    assert_eq!(
        said(&["say", "Hallo", "Welt", "in", "german"]),
        expected("Hallo Welt", german)
    );
    assert_eq!(
        said(&["show", "speaking", "Hallo", "in", "German"]),
        expected("Hallo", german)
    );
    assert_eq!(said(&["show", "speaking", "in", "German"]).1, german);
    // These are texts to the end.
    for text in ["Say it in German", "in German"] {
        assert_eq!(said(&["say", text]), expected(text, english));
    }
    for text in ["I live in Berlin", "I believe in it"] {
        let words: Vec<_> = ["say"].into_iter().chain(text.split(' ')).collect();
        assert_eq!(said(&words), expected(text, english));
    }
    let words = ["say", "-l", "en", "Say", "it", "in", "German"];
    assert_eq!(said(&words), expected("Say it in German", english));
    assert!(parsed("riggy say in German").is_err());
}

#[test]
fn a_name_chooses_whose_riggy_to_call() {
    for agent in AgentProgram::ALL {
        let name = agent.name().to_ascii_uppercase();
        for parts in [vec![name.as_str()], name.split(' ').collect()] {
            let call = |words: &[&str]| {
                invocation(
                    ["riggy"]
                        .into_iter()
                        .chain(parts.iter().copied())
                        .chain(words.iter().copied())
                        .map(str::to_owned),
                )
            };
            assert_eq!(call(&["appear"]), Ok(Invocation::Appear(agent)));
            assert_eq!(call(&["show", "up"]), Ok(Invocation::Appear(agent)));
            assert_eq!(
                call(&["show", "idle"]),
                Ok(Invocation::Show {
                    agent: Some(agent),
                    state: None
                })
            );
            for state in AgentState::ALL {
                assert_eq!(
                    call(&["show", &state.to_string()]),
                    Ok(Invocation::Show {
                        agent: Some(agent),
                        state: Some(state)
                    })
                );
            }
            assert_eq!(call(&["repeat"]), Ok(Invocation::Repeat(Some(agent))));
            let say = Ok(Invocation::Say {
                agent: Some(agent),
                text: "Hallo".into(),
                language: Language::German,
            });
            assert_eq!(call(&["say", "Hallo", "in", "German"]), say);
            assert_eq!(call(&["show", "speaking", "Hallo", "in", "German"]), say);
            assert!(
                matches!(call(&["show", "speaking"]), Ok(Invocation::Say { agent: Some(chosen), .. }) if chosen == agent)
            );
            for wrong in [
                &[][..],
                &["repeat", "twice"],
                &["appear", "now"],
                &["show", "up", "now"],
            ] {
                assert!(call(wrong).is_err());
            }
        }
    }
    assert!(parsed("riggy claude show idle").is_err());
}

#[test]
fn repeat_takes_nothing_else() {
    assert_eq!(parsed("riggy repeat"), Ok(Invocation::Repeat(None)));
    assert!(parsed("riggy repeat twice").is_err());
}

#[test]
fn show_takes_every_state_and_speaks_with_or_without_a_text() {
    assert_eq!(
        parsed("riggy show idle"),
        Ok(Invocation::Show {
            agent: None,
            state: None
        })
    );
    for state in AgentState::ALL {
        let line = format!("riggy show {state}");
        assert_eq!(
            parsed(&line),
            Ok(Invocation::Show {
                agent: None,
                state: Some(state)
            })
        );
    }
    assert_eq!(parsed("riggy show speaking Hi"), parsed("riggy say Hi"));
    assert!(matches!(
        parsed("riggy show speaking"),
        Ok(Invocation::Say { .. })
    ));
    for wrong in ["riggy show", "riggy show dance", "riggy show done Hi"] {
        assert!(parsed(wrong).is_err(), "{wrong}");
    }
}
