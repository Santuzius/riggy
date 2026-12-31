//! The user's own word list for the present voice model: how names, abbreviations and foreign words are spoken.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::rc::Rc;

use godot::classes::control::SizeFlags;
use godot::classes::{HBoxContainer, LineEdit, VBoxContainer};
use godot::prelude::*;
use riggy_domain::language::Language;
use riggy_domain::messages::Request;
use riggy_domain::settings::{VoiceModel, WordChange};

use crate::settings::rows::{Page, SharedDesk, button, field, label, option_button, when_finished};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    let shown = Rc::new(Cell::new(Language::English));

    let mut whose = label("", "Hint");
    page.add(&whose);
    page.keep_fresh(move |state| {
        let (this, other) = match state.settings().speech.model {
            VoiceModel::Large => ("large", "small"),
            VoiceModel::Small => ("small", "large"),
        };
        whose.set_text(&format!("These words count for the {this} voice model. The {other} one reads words differently, so it has lists of its own; choose the model on the page \"Speech\"."));
    });

    page.group("Default words");
    page.switch(
        "Default word list",
        "Comes with Riggy and says how names and abbreviations are spoken",
        |s| &mut s.speech.default_words,
    );
    let mut note = label(
        "Your own words are kept separately and win over the default ones. To leave out a default word, add it below with the same text on both sides.",
        "Hint",
    );
    page.add_below(&note);
    page.keep_fresh(move |state| note.set_visible(state.settings().speech.default_words));

    page.group("New entry");
    let mut languages = option_button();
    for language in Language::ALL {
        languages.add_item(language.name());
    }
    let (choosing, desk) = (shown.clone(), page.desk());
    languages.signals().item_selected().connect(move |chosen| {
        choosing.set(Language::ALL[chosen as usize]);
        desk.borrow_mut().look_again();
    });
    page.row(
        "Language",
        "The same word can be spoken differently in each",
        &languages,
    );
    let (written, spoken) = (field("As it is written"), field("As it is spoken"));
    let entry = {
        let (written, spoken) = (written.clone(), spoken.clone());
        let (shown, desk) = (shown.clone(), page.desk());
        move || {
            let entry = [&written, &spoken].map(|field| field.get_text().to_string());
            let [word, sound] = entry.map(|text| text.trim().to_owned());
            if !word.is_empty() && !sound.is_empty() {
                for mut field in [written.clone(), spoken.clone()] {
                    field.clear();
                }
                keep(&desk, shown.get(), &word, Some(sound));
            }
        }
    };
    let on_enter = entry.clone();
    spoken
        .signals()
        .text_submitted()
        .connect(move |_| on_enter());
    page.add(&line(&[&written, &spoken], button("Add", entry)));

    page.group("Your words");
    let mut list = VBoxContainer::new_alloc();
    page.add(&list);
    let desk = page.desk();
    let mut present: Option<Language> = None;
    let mut entries: BTreeMap<String, Entry> = BTreeMap::new();
    page.keep_fresh(move |state| {
        let language = shown.get();
        let words = state.words().get(&language).cloned().unwrap_or_default();
        if present == Some(language) && entries.keys().eq(words.keys()) {
            // The lines stay: the user may be pressing a button in one of them just now.
            for (entry, sound) in entries.values_mut().zip(words.values()) {
                entry.sounds_like(sound);
            }
            return;
        }
        present = Some(language);
        entries.clear();
        for mut old in list.get_children().iter_shared() {
            old.queue_free();
        }
        for (word, sound) in &words {
            let entry = Entry::new(&desk, language, word, sound);
            list.add_child(&entry.line);
            entries.insert(word.clone(), entry);
        }
        if words.is_empty() {
            let nothing = format!("There is no word for {language} yet.");
            list.add_child(&label(&nothing, "Hint"));
        }
    });
    page
}

/// An entry of the list, which can be changed, heard and removed.
struct Entry {
    line: Gd<HBoxContainer>,
    spoken: Gd<LineEdit>,
    /// How the core knows it.
    sound: Rc<RefCell<String>>,
}

impl Entry {
    fn new(desk: &SharedDesk, language: Language, word: &str, sound: &str) -> Self {
        let (mut written, mut spoken) = (field(""), field(""));
        written.set_text(word);
        written.set_editable(false);
        spoken.set_text(sound);
        let sound = Rc::new(RefCell::new(sound.to_owned()));
        let (changing, before, name) = (desk.clone(), sound.clone(), word.to_owned());
        when_finished(&spoken, move |text| {
            if !text.is_empty() && text != *before.borrow() {
                keep(&changing, language, &name, Some(text));
            }
        });
        let (listening, name) = (desk.clone(), word.to_owned());
        let listen = button("Listen", move || {
            // A change of the field counts already, since it has lost the focus.
            listening.borrow_mut().ask(Request::Say {
                text: name.clone(),
                language,
            });
        });
        let (removing, name) = (desk.clone(), word.to_owned());
        let mut line = line(&[&written, &spoken], listen);
        line.add_child(&button("Remove", move || {
            keep(&removing, language, &name, None);
        }));
        Self {
            line,
            spoken,
            sound,
        }
    }

    /// The core knows it like this now.
    fn sounds_like(&mut self, sound: &str) {
        if *self.sound.borrow() != sound {
            *self.sound.borrow_mut() = sound.to_owned();
            if !self.spoken.has_focus() {
                self.spoken.set_text(sound);
            }
        }
    }
}

fn keep(desk: &SharedDesk, language: Language, written: &str, spoken: Option<String>) {
    desk.borrow_mut().change_word(WordChange {
        language,
        written: written.into(),
        spoken,
    });
}

fn line(fields: &[&Gd<LineEdit>], button: Gd<godot::classes::Button>) -> Gd<HBoxContainer> {
    let mut line = HBoxContainer::new_alloc();
    for field in fields {
        let mut field = (*field).clone();
        field.set_h_size_flags(SizeFlags::EXPAND_FILL);
        line.add_child(&field);
    }
    line.add_child(&button);
    line
}
