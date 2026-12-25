//! Riggy's voice.

use godot::classes::{CheckBox, GridContainer, HBoxContainer};
use godot::prelude::*;
use riggy_domain::language::Language;
use riggy_domain::messages::Request;
use riggy_domain::speech::ServerState;

use crate::settings::rows::{Page, Scale, SharedDesk, button, label, option_button};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Voice");
    let mut state = label("", "Hint");
    page.switch("Speech", "Riggy reads aloud what the agents say", |s| {
        &mut s.speech.on
    });
    page.add(&state);
    page.keep_fresh(move |desk| {
        state.set_text(&match &desk.offer().server {
            ServerState::Off => "Speech is off.".into(),
            ServerState::Starting => "The voice is starting…".into(),
            ServerState::Ready => "The voice is ready.".into(),
            ServerState::Failed(reason) => format!("No voice: {reason}."),
        });
    });
    voice(&mut page);
    let tempo = Scale {
        from: 0.5,
        to: 2.5,
        step: 0.05,
        written: |value| format!("{value:.2}×"),
    };
    page.slider("Tempo", "", tempo, |s| &mut s.speech.tempo);
    let pause = Scale {
        from: 0.0,
        to: 10.0,
        step: 0.5,
        written: |value| format!("{value:.1} s"),
    };
    page.slider("Pause between two texts", "", pause, |s| {
        &mut s.speech.pause
    });

    page.group("Languages");
    page.add(&label("Agents may speak these languages. Numbers and units are written out in English and German only.", "Hint"));
    languages(&mut page);

    page.group("Speech server");
    page.text(
        "Address",
        "Empty for the one that comes with Riggy",
        "http://127.0.0.1:8080",
        |s| &mut s.speech.server,
    );
    page
}

/// The voices of the server, and a button to hear the chosen one.
fn voice(page: &mut Page) {
    let mut voices = option_button();
    let desk = page.desk();
    let names = voices.clone();
    voices.signals().item_selected().connect(move |chosen| {
        let name = names.get_item_text(chosen as i32).to_string();
        desk.borrow_mut()
            .change(|settings| settings.speech.voice = name);
    });
    let desk = page.desk();
    let listen = button("Listen", move || {
        let mut desk = desk.borrow_mut();
        let languages = &desk.settings().speech.languages;
        let language = *languages.first().unwrap_or(&Language::English);
        let text = match language {
            Language::German => "Hallo, ich bin Riggy. So klinge ich.",
            _ => "Hello, I am Riggy. This is how I sound.",
        };
        desk.ask(Request::Say {
            text: text.into(),
            // Any other language would read an English sentence with its own sounds.
            language: match language {
                Language::German => language,
                _ => Language::English,
            },
        });
    });
    let mut control = HBoxContainer::new_alloc();
    control.add_child(&voices);
    control.add_child(&listen);
    page.row("Voice", "", &control);
    page.keep_fresh(move |desk| {
        let present = &desk.settings().speech.voice;
        let offered = &desk.offer().voices;
        // Without a server at least the chosen one is there.
        let missing = (!offered.contains(present)).then_some(present);
        let names: Vec<_> = offered.iter().chain(missing).collect();
        let shown = (0..voices.get_item_count()).map(|item| voices.get_item_text(item).to_string());
        if !names.iter().copied().eq(shown.collect::<Vec<_>>().iter()) {
            voices.clear();
            for name in &names {
                voices.add_item(name.as_str());
            }
        }
        let chosen = names.iter().position(|name| *name == present);
        voices.select(chosen.map_or(-1, |number| number as i32));
    });
}

fn languages(page: &mut Page) {
    let mut grid = GridContainer::new_alloc();
    grid.set_columns(5);
    for language in Language::ALL {
        let mut control = CheckBox::new_alloc();
        control.set_text(language.name());
        let desk = page.desk();
        control.signals().toggled().connect(move |on| {
            desk.borrow_mut().change(|settings| {
                let languages = &mut settings.speech.languages;
                languages.retain(|other| *other != language);
                if on {
                    languages.push(language);
                    languages.sort();
                }
            });
        });
        grid.add_child(&control);
        page.keep_fresh(move |desk| {
            let languages = &desk.settings().speech.languages;
            let on = languages.contains(&language);
            control.set_pressed_no_signal(on);
            // One has to stay.
            control.set_disabled(on && languages.len() == 1);
        });
    }
    page.add(&grid);
}
