use super::*;

#[test]
fn a_section_with_rules_follows_the_settings_and_goes_with_them() {
    let scene = scene(false);
    let files = || scene.files.0.lock().unwrap().clone();
    scene.riggy.look_after_rules();
    assert!(files().is_empty());
    let events = scene.riggy.settings_joined();

    scene.riggy.change_settings(|s| s.rules.codex.on = true);
    scene.riggy.look_after_rules();
    let usual = AgentProgram::Codex.rules_file().unwrap();
    assert!(files()[usual].contains("`riggy`"));
    let offers = || {
        let offers = events.try_iter().filter_map(|event| match event {
            Event::Offer(offer) => Some(offer),
            _ => None,
        });
        offers.last().unwrap()
    };
    assert_eq!(offers().skills[0].name, "talk");

    scene.riggy.change_settings(|s| {
        s.rules.codex.path = "elsewhere".into();
        s.skills.uses = [("talk".into(), SkillUse::Always)].into();
    });
    scene.riggy.look_after_rules();
    assert!(!files().contains_key(usual));
    assert!(files()["elsewhere"].contains("Be brief."));

    scene
        .riggy
        .change_settings(|s| s.rules.codex.path = "broken".into());
    scene.riggy.look_after_rules();
    assert!(files().is_empty());
    assert_eq!(offers().rules_trouble.len(), 1);
    scene.riggy.change_settings(|s| s.rules.codex.on = false);
    scene.riggy.look_after_rules();
    let offer = offers();
    assert!(offer.rules_trouble.is_empty() && offer.skills.is_empty());
}

#[test]
fn the_user_learns_what_became_of_an_entry() {
    let scene = scene(false);
    let events = scene.riggy.settings_joined();
    let outcome = |agent, server| {
        scene.riggy.enter(agent, server);
        let last = events.try_iter().last();
        let Some(Event::Entered { outcome, .. }) = last else {
            panic!("{last:?}");
        };
        outcome
    };
    let (speaking, browsing) = (McpServer::Speaking, McpServer::Browsing);
    assert_eq!(
        outcome(AgentProgram::ClaudeCode, speaking),
        "Claude Code knows riggy now. Start it anew."
    );
    assert_eq!(
        outcome(AgentProgram::ClaudeCode, browsing),
        "Claude Code already had an entry for riggy-browser, which stays as it is."
    );
    assert_eq!(
        outcome(AgentProgram::Codex, speaking),
        "This did not work: no"
    );
}

#[test]
fn the_user_chooses_whether_codex_is_held() {
    let scene = scene(false);
    assert!(!scene.riggy.wakes_codex());
    let events = scene.riggy.settings_joined();
    for is_on in [true, false] {
        scene.riggy.wake_codex(is_on);
        assert_eq!(scene.riggy.wakes_codex(), is_on);
        let Some(Event::Offer(offer)) = events.try_iter().last() else {
            panic!("no offer");
        };
        assert_eq!(offer.wakes_codex, Some(is_on));
    }
}

#[test]
fn a_page_is_opened_before_the_user_is_told() {
    let scene = scene(false);
    let page = |url: &str| Page {
        url: url.into(),
        reason: PageReason::SignIn,
        text: "Please sign in".into(),
        language: Language::English,
    };
    let broken = scene.riggy.shows(&codex(), page("https://broken.org"));
    assert_eq!(broken, Err("the browser is broken".into()));
    assert_eq!(scene.riggy.present(), None);
    let answer = scene.riggy.shows(&codex(), page("https://example.org"));
    assert_eq!(answer, Ok(Answer::Delivered));
    assert_eq!(*scene.browser.0.lock().unwrap(), ["https://example.org"]);
    assert_eq!(scene.riggy.present().unwrap().state, AgentState::Question);
}

#[test]
fn the_browser_for_agents_can_be_changed() {
    let scene = scene(false);
    let edge = InstalledBrowser {
        key: "edge".into(),
        name: "Microsoft Edge".into(),
    };
    scene.browser.1.lock().unwrap().browsers = vec![edge];
    assert!(!scene.riggy.has_browser());
    scene.riggy.look_for_browsers();
    assert!(scene.riggy.has_browser());

    let events = scene.riggy.settings_joined();
    let offered = || {
        let offers = events.try_iter().filter_map(|event| match event {
            Event::Offer(offer) => Some(offer.browser.unwrap()),
            _ => None,
        });
        offers.collect::<Vec<_>>()
    };
    assert_eq!(offered().len(), 1);
    let none = BrowserChange::Use(agent_browser::NONE.into());
    scene.riggy.change_browser(&none);
    assert!(!scene.riggy.has_browser());
    assert_eq!(offered()[0].in_use(), Some(agent_browser::NONE));
    // A switch that did not work has to turn back.
    scene
        .riggy
        .change_browser(&BrowserChange::HideFromTaskbar(true));
    assert_eq!(offered().len(), 1);
}

#[test]
fn everyone_hears_how_far_the_voice_is() {
    let Scene { riggy, .. } = scene(false);
    let events = riggy.settings_joined();
    riggy.download_voice();
    riggy.stop_download();
    let files: Vec<VoiceFiles> = events
        .try_iter()
        .filter_map(|event| match event {
            Event::Offer(offer) => Some(offer.voice_files),
            _ => None,
        })
        .collect();
    let coming = VoiceFiles::Coming { here: 1, whole: 2 };
    assert_eq!(
        files,
        [VoiceFiles::Missing(2), coming, VoiceFiles::Missing(2)]
    );
}

#[test]
fn riggy_asks_for_updates_only_if_the_user_wants_that() {
    let Scene {
        riggy,
        search,
        plugins,
        reader,
        ..
    } = scene(false);
    let asked = || {
        riggy.look_around();
        search.1.load(Ordering::Relaxed)
    };
    riggy.change_settings(|settings| settings.servers.searching = true);
    riggy.update_search();
    assert_eq!(asked(), 0);
    riggy.change_settings(|settings| settings.search.updates = true);
    assert_ne!(asked(), 0);
    let before = asked();
    riggy.change_settings(|settings| settings.servers.searching = false);
    assert_eq!(asked(), before);
    riggy.change_settings(|settings| settings.search.in_browser = true);
    assert_ne!(asked(), before);

    let asked = || plugins.1.load(Ordering::Relaxed);
    riggy.change_settings(|settings| settings.servers.browsing = true);
    riggy.look_around();
    assert_eq!(asked(), 0);
    riggy.change_settings(|settings| settings.reading.updates = true);
    riggy.look_around();
    assert_ne!(asked(), 0);

    let asked = || reader.1.load(Ordering::Relaxed);
    assert_eq!(asked(), 0);
    riggy.change_settings(|settings| settings.reading.browser_updates = true);
    riggy.look_around();
    assert_ne!(asked(), 0);
}

#[test]
fn the_page_for_searching_follows_the_settings() {
    let Scene { riggy, .. } = scene(false);
    let page = || riggy.offer.lock().unwrap().search_page.clone();
    assert_eq!(page(), PageState::Closed);
    riggy.change_settings(|settings| settings.search.in_browser = true);
    assert_eq!(page(), PageState::Open);
    riggy.change_settings(|settings| settings.search.port = 80);
    assert!(matches!(page(), PageState::Blocked(_)));
    riggy.change_settings(|settings| settings.search.in_browser = false);
    assert_eq!(page(), PageState::Closed);
}

#[test]
fn a_vpn_that_cannot_be_used_is_named() {
    let Scene { riggy, .. } = scene(false);
    let missing = ("missing.conf".to_owned(), "it is missing".to_owned());
    for (files, faults) in [
        (vec!["missing.conf"], vec![missing.clone()]),
        (vec!["vpn.conf", "", " missing.conf"], vec![missing]),
        (vec!["vpn.conf"], vec![]),
        (vec![], vec![]),
    ] {
        let files = files.into_iter().map(Into::into).collect();
        riggy.change_settings(|settings| settings.vpn.files = files);
        assert_eq!(riggy.offer.lock().unwrap().vpn_faults, faults);
    }
}

#[test]
fn an_import_brings_everything_but_programs_and_a_reset_keeps_the_vpns() {
    let Scene { riggy, .. } = scene(false);
    let (program, file) = (vec!["someone's".to_owned()], "home.conf".to_owned());
    riggy.change_settings(|settings| {
        settings.speech.pause = 5.0;
        settings.browser.browser_mcp = program;
        settings.vpn.files = vec![file.clone()];
    });
    riggy.export("riggy.toml");
    riggy.change_settings(|settings| {
        settings.speech.pause = 1.0;
        settings.browser.browser_mcp.clear();
    });
    riggy.import("riggy.toml");
    assert_eq!(riggy.settings().speech.pause, 5.0);
    assert!(riggy.settings().browser.browser_mcp.is_empty());

    riggy.reset();
    let mut fresh = Settings::fresh();
    fresh.vpn.files = vec![file];
    assert_eq!(riggy.settings(), fresh);
}

#[test]
fn an_agent_that_speaks_is_one_that_the_user_works_with() {
    let Scene { riggy, .. } = scene(false);
    riggy.change_settings(|settings| settings.agents.used.clear());
    riggy.spoke(&codex(), message("Hello"));
    let used = riggy.settings().agents.used;
    assert_eq!(Vec::from_iter(used), [AgentProgram::Codex]);
}
