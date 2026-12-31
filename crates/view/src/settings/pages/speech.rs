//! Riggy's voice.

use godot::classes::control::SizeFlags;
use godot::classes::{CheckBox, GridContainer, HBoxContainer, ProgressBar, VBoxContainer};
use godot::prelude::*;
use riggy_domain::language::Language;
use riggy_domain::messages::Request;
use riggy_domain::settings::{EffectStrength, VoiceModel};
use riggy_domain::speech::{ServerState, VoiceEffect, VoiceFiles};

use crate::settings::desk::Desk;
use crate::settings::rows::{Page, Scale, SharedDesk, button, label, option_button};

const MODELS: [(&str, VoiceModel); 2] =
    [("Large", VoiceModel::Large), ("Small", VoiceModel::Small)];

const EFFECTS: [(&str, VoiceEffect); 6] = [
    ("None", VoiceEffect::None),
    ("Radio", VoiceEffect::Radio),
    ("Radio, strong", VoiceEffect::RadioStrong),
    ("Tinny", VoiceEffect::Tinny),
    ("Intercom", VoiceEffect::Intercom),
    ("Hologram", VoiceEffect::Hologram),
];

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Voice");
    speaking(&mut page);
    voice(&mut page);
    let tempo = Scale {
        from: 0.5,
        to: 2.5,
        step: 0.05,
        written: |value| format!("{value:.2}×"),
    };
    page.slider("Tempo", "", tempo, |s| &mut s.speech.tempo);
    effect(&mut page);
    let pause = Scale {
        from: 0.0,
        to: 10.0,
        step: 0.5,
        written: |value| format!("{value:.1} s"),
    };
    page.slider("Pause between two texts", "", pause, |s| {
        &mut s.speech.pause
    });
    others(&mut page);

    page.group("Languages");
    page.add(&label("Agents may speak these languages. Numbers and units are written out in English and German only.", "Hint"));
    languages(&mut page);

    page.group("Where the voice comes from");
    source(&mut page);
    page
}

/// What the voice sounds like, how strongly, and how much noise is behind it.
fn effect(page: &mut Page) {
    page.choice(
        "Voice effect",
        "\"Listen\" above plays the voice with it",
        &EFFECTS,
        |s| &mut s.speech.effect,
    );
    let (from, to) = EffectStrength::LIMITS;
    let strength = Scale {
        from,
        to,
        step: 0.05,
        written: |value| format!("{:.0} %", value * 100.0),
    };
    page.slider_for(
        "Effect strength",
        "How much it changes the voice; every effect keeps its own",
        strength,
        |settings| settings.speech.delivery().strength,
        |settings, value| {
            let speech = &mut settings.speech;
            if let Some(strength) = speech.strength.of(speech.effect) {
                *strength = value;
            }
        },
    );
    page.only_while(|desk| desk.settings().speech.effect != VoiceEffect::None);
    let noise = Scale {
        from: 0.0,
        to: 1.0,
        step: 0.05,
        written: |value| format!("{:.0} %", value * 100.0),
    };
    page.slider_for(
        "Background noise",
        "Every kind of effect keeps its own strength",
        noise,
        |settings| settings.speech.delivery().noise,
        |settings, value| {
            let speech = &mut settings.speech;
            if let Some(noise) = speech.noise.of(speech.effect) {
                *noise = value;
            }
        },
    );
    page.only_while(|desk| {
        let speech = &desk.settings().speech;
        { speech.noise }.of(speech.effect).is_some()
    });
}

/// Whether and how much other programs get quieter while Riggy speaks.
fn others(page: &mut Page) {
    page.switch(
        "Make other sounds quieter",
        "What other programs play, while Riggy speaks",
        |s| &mut s.speech.dim_others,
    );
    page.only_while(|desk| desk.offer().can_dim);
    let dimming = Scale {
        from: 0.1,
        to: 1.0,
        step: 0.05,
        written: |value| format!("{:.0} %", value * 100.0),
    };
    page.slider(
        "How much quieter",
        "As if you turned their volume down by this much; at 100 % they are silent",
        dimming,
        |s| &mut s.speech.dimming,
    );
    page.only_while(|desk| desk.offer().can_dim && desk.settings().speech.dim_others);
    page.switch(
        "Make calls quieter too",
        "A program that uses the microphone counts as a call",
        |s| &mut s.speech.dim_calls,
    );
    page.only_while(|desk| desk.offer().can_dim && desk.settings().speech.dim_others);
}

/// Whether Riggy speaks, and whether it can.
pub(super) fn speaking(page: &mut Page) {
    let mut state = label("", "Hint");
    page.switch(
        "Speech",
        "Riggy reads aloud what the agents say. The voice is made on this computer",
        |s| &mut s.speech.on,
    );
    page.add(&state);
    page.keep_fresh(move |desk| {
        state.set_text(&match &desk.offer().server {
            _ if desk.is_asleep() => "Riggy is asleep.".into(),
            ServerState::Off => "Speech is off.".into(),
            ServerState::Starting => "The voice is starting…".into(),
            ServerState::Ready => "The voice is ready.".into(),
            ServerState::Failed(_) if needs_files(desk) => {
                "There is no voice yet: its files are missing.".into()
            }
            ServerState::Failed(reason) => format!("No voice: {reason}."),
        });
    });
}

/// Which voice model Riggy uses, whether its files are here, and other servers.
pub(super) fn source(page: &mut Page) {
    page.choice(
        "Voice model",
        "The small one needs less graphics memory and sounds a little less clear",
        &MODELS,
        |s| &mut s.speech.model,
    );
    files(page);
    page.text(
        "Folder",
        "For those who have the files already; empty for Riggy's own",
        "~/models",
        |s| &mut s.speech.model_folder,
    );
    page.text(
        "Address",
        "Of a speech server that runs already; empty for the one that comes with Riggy",
        "http://127.0.0.1:8080",
        |s| &mut s.speech.server,
    );
}

/// Riggy's own server would run if it had its files.
fn needs_files(desk: &Desk) -> bool {
    desk.settings().speech.server.is_empty() && desk.offer().voice_files != VoiceFiles::Present
}

/// Whether the files of the voice model are here, and the button that gets them.
fn files(page: &mut Page) {
    let mut state = label("", "Hint");
    state.set_h_size_flags(SizeFlags::EXPAND_FILL);
    state.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let desk = page.desk();
    let mut press = button("", move || {
        let mut desk = desk.borrow_mut();
        let is_coming = matches!(desk.offer().voice_files, VoiceFiles::Coming { .. });
        desk.ask(if is_coming {
            Request::StopDownload
        } else {
            Request::DownloadVoice
        });
    });
    let mut bar = ProgressBar::new_alloc();
    bar.set_max(1.0);
    bar.set_step(0.0);
    bar.set_show_percentage(false);
    let mut line = HBoxContainer::new_alloc();
    line.add_child(&state);
    line.add_child(&press);
    let mut lines = VBoxContainer::new_alloc();
    lines.add_child(&line);
    lines.add_child(&bar);
    page.add(&lines);
    page.keep_fresh(move |desk| {
        let files = &desk.offer().voice_files;
        let is_needed = desk.settings().speech.server.is_empty();
        let (written, act) = match files {
            _ if !is_needed => (
                "The speech server at the address below has its own.".into(),
                "",
            ),
            VoiceFiles::Present => ("Its files are on this computer.".into(), ""),
            VoiceFiles::Missing(size) => (
                format!(
                    "{} are still to be downloaded from Hugging Face.",
                    amount(*size)
                ),
                "Download",
            ),
            VoiceFiles::Coming { here, whole } if here == whole => {
                ("Checking the files…".into(), "Stop")
            }
            VoiceFiles::Coming { here, whole } => {
                (format!("{} of {}", amount(*here), amount(*whole)), "Stop")
            }
            VoiceFiles::Failed(reason) => {
                (format!("The download did not work: {reason}."), "Try again")
            }
        };
        state.set_text(&written);
        press.set_text(act);
        press.set_visible(!act.is_empty());
        bar.set_visible(false);
        if let VoiceFiles::Coming { here, whole } = files {
            bar.set_visible(is_needed);
            bar.set_value(*here as f64 / *whole as f64);
        }
    });
}

/// A number of bytes for people.
fn amount(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        size if size < 1000.0 => format!("{size:.0} MB"),
        size => format!("{:.2} GB", size / 1e3),
    }
}

/// The voices of the server, and a button to hear the chosen one.
pub(super) fn voice(page: &mut Page) {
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
