use std::collections::BTreeMap;

use riggy_domain::language::Language;
use riggy_domain::look::Rgb;
use riggy_domain::settings::{Bubbles, Place, Suggestions, View, VoiceSettings};

use super::*;

const LARGE: VoiceModel = VoiceModel::Large;
const SMALL: VoiceModel = VoiceModel::Small;

/// A store in a folder of its own for each test.
fn store(test: &str) -> SettingsFiles {
    let folder = std::env::temp_dir().join(format!("riggy-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    SettingsFiles::new(folder)
}

#[test]
fn settings_come_back_as_they_were_kept() {
    let store = store("kept");
    assert_eq!(store.settings(), Ok(Settings::fresh()));
    let mut settings = Settings::default();
    settings.speech.languages.push(Language::French);
    settings.speech.voice.name = "ryan".into();
    settings.agent_voices.insert(
        AgentProgram::Codex,
        VoiceSettings {
            name: "aiden".into(),
            tempo: 1.7,
            ..VoiceSettings::default()
        },
    );
    settings.view.shown = View::Off;
    let colours = AgentColours {
        holo_color: Some(Rgb(0x808DED)),
        paint_secondary: None,
    };
    let colours = BTreeMap::from([(AgentProgram::OpenCode, colours)]);
    settings.view.agent_colors = colours;
    let place = MascotPlace {
        size: 500,
        places: vec![Place {
            screen: "second".into(),
            from_right: 500,
            from_bottom: 222,
        }],
        ..MascotPlace::default()
    };
    settings
        .view
        .agent_places
        .insert(AgentProgram::Codex, place);
    store.keep(&settings).unwrap();
    let saved = std::fs::read_to_string(store.settings_file()).unwrap();
    let written: toml::Value = toml::from_str(&saved).unwrap();
    assert_eq!(written["speech"]["voice"].as_str(), Some("ryan"));
    assert_eq!(
        written["agent_voices"]["codex"]["voice"].as_str(),
        Some("aiden")
    );
    assert_eq!(
        written["view"]["agent_colors"]["opencode"]["holo_color"].as_str(),
        Some("#808DED")
    );
    assert_eq!(store.settings(), Ok(settings));
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn antigravity_starts_with_default_settings_and_keeps_its_own_choices() {
    let mut settings = stored_settings(
        r##"
                [speech]
                voice = "ryan"
                [agent_voices.codex]
                voice = "aiden"
                [rules.codex]
                on = true
                [view.agent_colors.opencode]
                holo_color = "#808DED"
            "##,
        false,
    )
    .unwrap();
    let agent = AgentProgram::Antigravity;
    assert_eq!(settings.voice(Some(agent)).name, "ryan");
    assert_eq!(settings.rules.file(agent), None);
    assert_eq!(settings.view.look_of(agent).holo_color, Rgb(0x00B95C));
    assert_eq!(settings.view.look_of(agent).paint_secondary, Rgb(0x3186FF));

    settings.rules.antigravity.on = true;
    settings.agent_voices.insert(
        agent,
        VoiceSettings {
            name: "serena".into(),
            ..VoiceSettings::default()
        },
    );
    settings.view.show_for(agent, View::Off);
    let saved = toml::to_string(&settings).unwrap();
    assert!(saved.contains("[rules.antigravity]"));
    let reloaded = stored_settings(&saved, false).unwrap();
    assert_eq!(reloaded, settings);
    assert_eq!(reloaded.rules.file(agent), Some("~/.gemini/AGENTS.md"));
    assert_eq!(
        reloaded.rules.file(AgentProgram::Codex),
        Some("~/.codex/AGENTS.md")
    );
    assert_eq!(reloaded.voice(Some(AgentProgram::Codex)).name, "aiden");
    assert_eq!(
        reloaded.view.look_of(AgentProgram::OpenCode).holo_color,
        Rgb(0x808DED)
    );
}

#[test]
fn the_first_riggy_keeps_its_place_and_colours_from_before() {
    let text = r##"
            [view.mascot]
            size = 370
            turn = -0.25
            bubble_text = 20
            [[view.mascot.places]]
            screen = "eDP-1"
            from_right = 157
            from_bottom = 140
            [view.look]
            holo_color = "#00FF00"
            paint_secondary = "#763613"
            paint_primary = "#111111"
        "##;
    let settings = stored_settings(text, false).unwrap();
    let host = AgentProgram::HOST;
    let place = settings.view.place_of(host);
    assert_eq!((place.size, place.turn, place.tilt), (370, -0.25, 0.0));
    assert_eq!(place.places[0].from_right, 157);
    assert_eq!(settings.view.mascot.bubble_text, 20);
    let colours = &settings.view.agent_colors[&host];
    assert_eq!(colours.holo_color, Some(Rgb(0x00FF00)));
    assert_eq!(colours.paint_secondary, None);
    let look = settings.view.look_of(AgentProgram::Codex);
    assert_eq!(look.common.paint_primary, Rgb(0x111111));
    assert_eq!(look.holo_color, Rgb(0x717EFD));
    // Once kept, the file has no old parts any more.
    let kept = toml::to_string(&settings).unwrap();
    assert_eq!(stored_settings(&kept, false).unwrap(), settings);
    assert!(!kept.contains("[[view.mascot.places]]"));
}

#[test]
fn old_view_settings_keep_click_through_and_use_the_mascot() {
    let store = store("old-view");
    std::fs::create_dir_all(store.settings_file().parent().unwrap()).unwrap();
    for name in ["window", "room-wide", "room-tall"] {
        std::fs::write(
            store.settings_file(),
            format!("[view]\nshown = \"{name}\"\nclick_through = false\n"),
        )
        .unwrap();
        let settings = store.settings().unwrap();
        for agent in AgentProgram::ALL {
            assert_eq!(settings.view.shown_for(agent), View::Mascot);
            assert!(!settings.view.click_through_for(agent));
        }
    }
    let mut settings = store.settings().unwrap();
    settings.view.show_for(AgentProgram::Codex, View::Off);
    settings
        .view
        .toggle_click_through_for(AgentProgram::ClaudeCode);
    store.keep(&settings).unwrap();
    assert_eq!(store.settings().unwrap().view, settings.view);
}

#[test]
fn the_old_room_section_is_ignored() {
    let text =
        "[view]\nshown = \"off\"\n[view.room]\nwidth = 1280\nheight = 720\nmaximised = true\n";
    let settings = stored_settings(text, false).unwrap();
    assert_eq!(settings.view.shown, View::Off);
    assert!(
        toml::Value::try_from(&settings).unwrap()["view"]
            .get("room")
            .is_none()
    );
}

#[test]
fn values_that_cannot_work_are_replaced() {
    let store = store("usable");
    std::fs::create_dir_all(&store.folder).unwrap();
    let text = "[speech]\ntempo = 0.0\npause = -1.0\nlanguages = []\nnoise = { radio = 7, intercom = nan }\nstrength = { tinny = 0, radio_strong = 9, hologram = nan }\ndimming = 3\n";
    std::fs::write(store.settings_file(), text).unwrap();
    let speech = store.settings().unwrap().speech;
    // Whoever has written them has seen the settings, and keeps the features that were in use.
    assert!(store.settings().unwrap().set_up);
    assert_eq!(
        store.settings().unwrap().servers,
        Settings::default().servers
    );
    assert!(speech.on);
    assert_eq!((speech.voice.tempo, speech.pause), (0.5, 0.0));
    assert_eq!(speech.languages, Settings::default().speech.languages);
    assert_eq!(
        (speech.voice.noise.radio, speech.voice.noise.intercom),
        (1.0, 0.6)
    );
    let strength = speech.voice.strength;
    assert_eq!((strength.tinny, strength.radio_strong), (0.25, 1.5));
    assert_eq!((strength.hologram, strength.radio), (1.0, 1.0));
    assert_eq!(speech.dimming, 1.0);
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn voice_tempo_autostart_and_silence_are_taken_over() {
    let before =
        "voice = \"ryan\"\ntempo = 1.5\navatar = false\nmodel = \"Bally\"\nautostart = true\n";
    let settings = stored_settings(before, true).unwrap();
    assert_eq!(settings.speech.voice.name, "ryan");
    assert_eq!(settings.speech.voice.tempo, 1.5);
    assert!(settings.start.at_login);
    assert!(!settings.speech.on);
    assert_eq!(settings.view, Settings::default().view);
}

#[test]
fn thinking_levels_were_only_suggested_or_not_once() {
    let thinking = |line: &str| {
        let text = format!("[agents]\n{line}\n");
        stored_settings(&text, false).map(|settings| settings.agents.thinking)
    };
    assert_eq!(
        thinking("suggest_thinking = true").unwrap(),
        Suggestions::Suggest
    );
    assert_eq!(
        thinking("suggest_thinking = false").unwrap(),
        Suggestions::Off
    );
    assert_eq!(
        thinking("thinking = \"suggest-aloud\"").unwrap(),
        Suggestions::SuggestAloud
    );
    assert_eq!(thinking("").unwrap(), Suggestions::Suggest);
}

#[test]
fn bubbles_were_only_on_or_off_once() {
    let bubbles = |written: &str| {
        let text = format!("[view.mascot]\nbubbles = {written}\n");
        stored_settings(&text, false).map(|settings| settings.view.mascot.bubbles)
    };
    assert_eq!(bubbles("true").unwrap(), Bubbles::Always);
    assert_eq!(bubbles("false").unwrap(), Bubbles::Never);
    assert_eq!(bubbles("\"without-voice\"").unwrap(), Bubbles::WithoutVoice);
    assert!(bubbles("\"sometimes\"").is_err());
}

#[test]
fn settings_that_cannot_be_read_stay_until_new_ones_are_kept() {
    let store = store("broken");
    std::fs::create_dir_all(&store.folder).unwrap();
    std::fs::write(store.settings_file(), "[speech]\ntempo = fast").unwrap();
    assert!(store.settings().is_err());
    assert!(store.settings_file().exists());
    store.keep(&Settings::default()).unwrap();
    assert_eq!(store.settings(), Ok(Settings::default()));
    assert!(store.folder.join("settings.toml.broken").exists());
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn the_default_word_lists_can_be_read() {
    for text in [DEFAULT_WORDS, DEFAULT_WORDS_SMALL] {
        assert!(toml::from_str::<Words>(text).is_ok());
    }
}

#[cfg(unix)]
#[test]
fn a_linked_word_list_changes_where_it_is_kept() {
    let store = store("linked");
    let kept = store.folder.join("elsewhere.toml");
    std::fs::create_dir_all(&store.folder).unwrap();
    std::os::unix::fs::symlink(&kept, store.words_file(LARGE)).unwrap();
    let change = WordChange {
        language: Language::English,
        written: "nginx".into(),
        spoken: Some("engine X".into()),
    };
    // While the target is away, nothing takes the place of the link.
    assert!(store.words(LARGE).is_empty());
    assert!(store.change_word(LARGE, &change).is_err());
    assert!(store.words_file(LARGE).is_symlink());

    std::fs::write(&kept, NEW_WORDS).unwrap();
    store.change_word(LARGE, &change).unwrap();
    assert!(store.words_file(LARGE).is_symlink());
    assert!(!kept.is_symlink());
    assert_eq!(store.words(LARGE)[&Language::English]["nginx"], "engine X");
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn the_word_list_starts_with_an_explanation() {
    let store = store("words");
    assert!(store.words(LARGE).values().all(|words| words.is_empty()));
    std::fs::write(
        store.words_file(LARGE),
        format!("{NEW_WORDS}\nnginx = \"Engine X\""),
    )
    .unwrap();
    assert_eq!(store.words(LARGE)[&Language::German]["nginx"], "Engine X");

    let change = |language, written: &str, spoken: Option<&str>| {
        let (written, spoken) = (written.into(), spoken.map(Into::into));
        store
            .change_word(
                LARGE,
                &WordChange {
                    language,
                    written,
                    spoken,
                },
            )
            .unwrap();
    };
    change(Language::French, "l'API v2", Some("l'A P I"));
    change(Language::German, "nginx", None);
    let words = store.words(LARGE);
    assert_eq!(words[&Language::French]["l'API v2"], "l'A P I");
    assert!(words[&Language::German].is_empty());
    // The user's own remarks stay.
    let text = std::fs::read_to_string(store.words_file(LARGE)).unwrap();
    assert!(text.starts_with("# How Riggy"));
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn each_voice_model_has_a_word_list_of_its_own() {
    let store = store("models");
    let change = |model, spoken: &str| {
        let change = WordChange {
            language: Language::English,
            written: "NixOS".into(),
            spoken: Some(spoken.into()),
        };
        store.change_word(model, &change).unwrap();
    };
    let spoken = |model| store.words(model)[&Language::English]["NixOS"].clone();
    change(LARGE, "Nix-OS");
    // The words from the time of a single list stay.
    assert_eq!(spoken(SMALL), "Nix-OS");
    change(SMALL, "Nix O S");
    assert_eq!(
        (spoken(LARGE), spoken(SMALL)),
        ("Nix-OS".into(), "Nix O S".into())
    );
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[cfg(unix)]
#[test]
fn a_linked_word_list_is_only_for_the_large_model() {
    let store = store("one-link");
    std::fs::create_dir_all(&store.folder).unwrap();
    let kept = store.folder.join("elsewhere.toml");
    std::fs::write(&kept, DEFAULT_WORDS).unwrap();
    std::os::unix::fs::symlink(&kept, store.words_file(LARGE)).unwrap();
    assert!(store.words(SMALL).values().all(|words| words.is_empty()));
    std::fs::remove_dir_all(store.folder).unwrap();
}

#[test]
fn an_export_brings_settings_and_words_to_another_computer() {
    let (here, there) = (store("export"), store("import"));
    let mut settings = Settings::fresh();
    settings.speech.pause = 7.0;
    here.keep(&settings).unwrap();
    let word = |written: &str, spoken: &str| WordChange {
        language: Language::German,
        written: written.into(),
        spoken: Some(spoken.into()),
    };
    here.change_word(LARGE, &word("Riggy", "Riggi")).unwrap();
    there.change_word(LARGE, &word("Godot", "Godo")).unwrap();
    let file = here.folder.join("export.toml");
    let file = file.to_str().unwrap();
    here.export(&settings, file).unwrap();
    assert_eq!(there.import(file), Ok(settings));
    let words = &there.words(LARGE)[&Language::German];
    assert_eq!(words["Riggy"], "Riggi");
    assert_eq!(words["Godot"], "Godo");

    std::fs::write(file, "tempo = 3").unwrap();
    assert!(there.import(file).is_err());
}
