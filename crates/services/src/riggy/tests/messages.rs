use riggy_domain::agent::Page;
use riggy_domain::history::{Entry, Keeping, Told};

use super::*;

fn history(events: &Receiver<Event>) -> Vec<Entry> {
    let mut events = events.try_iter();
    let history = events.find_map(|event| match event {
        Event::History(entries) => Some(entries),
        _ => None,
    });
    history.expect("the window gets the history")
}

#[test]
fn a_window_gets_what_agents_have_told_and_what_they_tell_next() {
    let Scene { riggy, .. } = scene(false);
    let main = caller(AgentProgram::ClaudeCode, 2);
    riggy.spoke(&codex(), message("I read the files."));
    riggy.gave(&main, "Codex", "Read the files");
    let page = Page {
        url: "https://example.org".into(),
        reason: PageReason::SignIn,
        text: "Please sign in.".into(),
        language: Language::English,
    };
    riggy.shows(&main, page).unwrap();
    // The user's own texts are nothing that an agent has told.
    let _ = riggy.say("Hello", Language::English);

    let window = riggy.settings_joined();
    let entries = history(&window);
    let agents: Vec<_> = entries.iter().map(|entry| &*entry.agent).collect();
    assert_eq!(agents, ["Codex", "Claude Code", "Claude Code"]);
    let gave = Told::Gave {
        employee: "Codex".into(),
        task: "Read the files".into(),
    };
    assert_eq!(entries[1].what, gave);

    riggy.spoke(&codex(), message("Done."));
    let told = window.try_iter().find_map(|event| match event {
        Event::Told(entry) => Some(entry),
        _ => None,
    });
    let told = told.unwrap();
    assert_eq!(told.number, 4);
    assert!(matches!(told.what, Told::Said { text, .. } if text == "Done."));
}

#[test]
fn messages_are_saved_as_long_as_the_user_wants() {
    let Scene {
        riggy, messages, ..
    } = scene(false);
    riggy.spoke(&codex(), message("Saved"));
    assert_eq!(messages.saved().unwrap().len(), 1);
    riggy.change_settings(|settings| settings.messages.keep = Keeping::Off);
    assert_eq!(messages.saved(), None);
    assert_eq!(history(&riggy.settings_joined()).len(), 1);
}
