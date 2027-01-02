use riggy_domain::settings::MascotPlace;

use super::*;

#[test]
fn the_view_follows_the_last_visible_program_and_does_not_show_the_first() {
    let Scene {
        riggy, view, store, ..
    } = scene(false);
    let first = AgentProgram::ClaudeCode;
    let codex = codex();
    riggy.change_settings(|settings| settings.speech.on = false);
    riggy.show_for(first, View::Off);
    assert_eq!(view.last(), Some(false));
    assert_eq!(
        riggy.spoke(&codex, message("I am visible")),
        Answer::Delivered
    );
    assert_eq!(view.last(), Some(true));
    let _events = riggy.view_joined();
    assert!(!riggy.seen(first));
    assert!(riggy.seen(AgentProgram::Codex));
    riggy.left(codex.id);
    assert_eq!(view.last(), Some(false));
    riggy.view_left();
    assert_eq!(
        store.settings.lock().unwrap().view.shown_for(first),
        View::Off
    );
    assert_eq!(riggy.spoke(&codex, message("I am back")), Answer::Delivered);
    assert_eq!(view.last(), Some(true));
    riggy.change_settings(|settings| settings.speech.on = true);
    let _events = riggy.view_joined();
    assert_eq!(figures(&riggy), [AgentProgram::Codex]);
}

#[test]
fn a_new_view_shows_only_what_the_user_has_not_seen() {
    let Scene { riggy, .. } = scene(false);
    let is_known = |events: Receiver<Event>| {
        let mut shown = events.try_iter().filter_map(|event| match event {
            Event::Shown(present) => present.first().map(|present| present.known),
            _ => None,
        });
        shown.next()
    };
    let ask = |text: &str| {
        let state = AgentState::Question;
        riggy.spoke(
            &codex(),
            Message {
                state,
                ..message(text)
            },
        );
    };
    ask("Before any view");
    assert_eq!(is_known(riggy.view_joined()), Some(false));
    riggy.change_settings(|settings| settings.view.mascot.card = GraphicsCard::Strongest);
    ask("While the replacement starts");
    riggy.view_left();
    assert_eq!(is_known(riggy.view_joined()), Some(false));
    ask("In sight");
    riggy.view_left();
    assert_eq!(is_known(riggy.view_joined()), Some(true));
    riggy.view_left();
}

#[test]
fn the_settings_open_in_a_window_and_an_open_window_comes_to_the_front() {
    let Scene { riggy, view, .. } = scene(false);
    let opened = || view.1.load(Ordering::Relaxed);
    riggy.open_settings();
    assert_eq!(opened(), 1);
    let events = riggy.settings_joined();
    riggy.open_settings();
    assert!(events.try_iter().any(|event| event == Event::OpenSettings));
    assert_eq!(opened(), 2);
}

#[test]
fn the_settings_open_by_themselves_until_the_user_has_seen_them() {
    let store = Arc::new(FakeStore::default());
    let first = started(store.clone(), false, false);
    assert_eq!(first.view.1.load(Ordering::Relaxed), 1);
    first
        .riggy
        .change_settings(|settings| settings.set_up = true);
    let second = started(store, false, false);
    assert_eq!(second.view.1.load(Ordering::Relaxed), 0);
}

#[test]
fn a_view_that_crashes_changes_no_setting_and_can_be_started_again() {
    let Scene { riggy, view, .. } = scene(false);
    let events = riggy.view_joined();
    drop(events);
    riggy.view_left();
    assert_eq!(riggy.settings().view.shown, View::Mascot);
    let runs = view.0.lock().unwrap().len();
    riggy.show(View::Mascot);
    assert_eq!(view.0.lock().unwrap().len(), runs + 1);
}

#[test]
fn edits_of_the_file_count_at_once() {
    let Scene {
        riggy,
        store,
        autostart,
        ..
    } = scene(false);
    riggy.read_settings();
    assert_eq!(autostart.0.lock().unwrap().len(), 1);
    store.settings.lock().unwrap().start.at_login = true;
    store.settings.lock().unwrap().speech.on = false;
    riggy.read_settings();
    assert_eq!(autostart.last(), Some(true));
    assert_eq!(riggy.server_state(), ServerState::Off);
}

#[test]
fn riggies_greet_the_user_before_mascots_are_switched_on() {
    let Scene {
        riggy, view, store, ..
    } = scene(false);
    riggy.change_settings(|settings| settings.view.shown = View::Off);
    let places = [AgentProgram::Codex, AgentProgram::OpenCode];
    let places = places.map(|agent| (agent, MascotPlace::default()));
    riggy.greet(&places.into());
    assert_eq!(view.last(), Some(true));
    assert_eq!(
        figures(&riggy),
        [AgentProgram::Codex, AgentProgram::OpenCode]
    );
    let texts = || {
        let events = riggy.view_joined();
        let mut shown = events.try_iter().filter_map(|event| match event {
            Event::Shown(present) => Some(present),
            _ => None,
        });
        let present = shown.next().unwrap().into_iter();
        present.map(|it| it.session.text).collect::<Vec<_>>()
    };
    let hello = texts();
    riggy.welcome();
    assert_ne!(texts(), hello);
    riggy.end_greeting();
    assert!(figures(&riggy).is_empty());
    assert_eq!(view.last(), Some(false));
    assert_eq!(store.settings.lock().unwrap().view.shown, View::Off);
}
