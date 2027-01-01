//! The user's files in `~/.config/riggy/`: `settings.toml`, written by Riggy, and the word lists, written by the user: `words.toml` for the large voice model and `words_small.toml` for the small one.

use std::fmt::Display;
use std::io;
use std::path::PathBuf;

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::look::AgentColours;
use riggy_domain::ports::SettingsStore;
use riggy_domain::settings::{MascotPlace, Settings, VoiceModel, WordChange, Words};
use serde::Deserialize;
use toml_edit::DocumentMut;

use super::replace;

const NEW_WORDS: &str = include_str!("words.toml");
/// Those for the large voice model and for the small one.
const DEFAULT_WORDS: &str = include_str!("default_words.toml");
const DEFAULT_WORDS_SMALL: &str = include_str!("default_words_small.toml");

pub struct SettingsFiles {
    folder: PathBuf,
}

impl SettingsFiles {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder }
    }

    fn settings_file(&self) -> PathBuf {
        self.folder.join("settings.toml")
    }

    fn words_file(&self, model: VoiceModel) -> PathBuf {
        self.folder.join(match model {
            VoiceModel::Large => "words.toml",
            VoiceModel::Small => "words_small.toml",
        })
    }

    /// What a word list begins with. There was one list for both models once, so nobody shall lose the words from there; one that is a link belongs to the large model.
    fn first_words(&self, model: VoiceModel) -> String {
        let before = self.words_file(VoiceModel::Large);
        let before = match model {
            VoiceModel::Small if !before.is_symlink() => std::fs::read_to_string(before).ok(),
            _ => None,
        };
        before.unwrap_or_else(|| NEW_WORDS.into())
    }
}

impl SettingsStore for SettingsFiles {
    fn settings(&self) -> Result<Settings, String> {
        let file = self.settings_file();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::fresh()),
            Err(err) => return Err(format!("cannot read {}: {err}", file.display())),
        };
        stored_settings(&text, self.folder.join("speech-off").exists())
            .map(Settings::usable)
            .map_err(|err| format!("cannot read {}: {err}", file.display()))
    }

    fn keep(&self, settings: &Settings) -> Result<(), String> {
        let file = self.settings_file();
        if self.settings().is_err() {
            let aside = file.with_extension("toml.broken");
            if std::fs::rename(&file, &aside).is_ok() {
                eprintln!(
                    "riggy: the unreadable settings are now in {}",
                    aside.display()
                );
            }
        }
        toml::to_string(settings)
            .map_err(io::Error::other)
            .and_then(|text| replace(&file, &text))
            .map_err(|err| format!("cannot write the settings: {err}"))
    }

    fn words(&self, model: VoiceModel) -> Words {
        let file = self.words_file(model);
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            // A link whose target is away for the moment stays.
            Err(_) if file.is_symlink() => return Words::new(),
            Err(_) => {
                let text = self.first_words(model);
                let _ = replace(&file, &text);
                text
            }
        };
        toml::from_str(&text).unwrap_or_else(|err| {
            eprintln!("riggy: {}: {err}", file.display());
            Words::new()
        })
    }

    fn default_words(&self, model: VoiceModel) -> Words {
        let text = match model {
            VoiceModel::Large => DEFAULT_WORDS,
            VoiceModel::Small => DEFAULT_WORDS_SMALL,
        };
        toml::from_str(text).unwrap_or_else(|err| {
            eprintln!("riggy: the default word list: {err}");
            Words::new()
        })
    }

    fn change_word(&self, model: VoiceModel, change: &WordChange) -> Result<(), String> {
        let mut file = self.words_file(model);
        if file.is_symlink() {
            // The list may be kept elsewhere: the target changes, and the link stays.
            file = std::fs::canonicalize(&file)
                .map_err(|err| format!("Cannot change {}: {err}", file.display()))?;
        }
        let fault = |err: &dyn Display| format!("Cannot change {}: {err}", file.display());
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => self.first_words(model),
            Err(err) => return Err(fault(&err)),
        };
        let mut list: DocumentMut = text.parse().map_err(|err| fault(&err))?;
        let words = list
            .entry(change.language.code())
            .or_insert_with(toml_edit::table)
            .as_table_like_mut()
            .ok_or_else(|| fault(&"it is no word list"))?;
        match &change.spoken {
            Some(spoken) => words.insert(&change.written, toml_edit::value(spoken)),
            None => words.remove(&change.written),
        };
        replace(&file, &list.to_string()).map_err(|err| fault(&err))
    }
}

/// The settings in `text`, also as versions before 0.2 wrote them. Those kept in a file of its own that speech is off.
fn stored_settings(text: &str, speech_off_file: bool) -> Result<Settings, toml::de::Error> {
    #[derive(Deserialize)]
    struct Before {
        voice: String,
        tempo: f32,
        #[serde(default)]
        autostart: bool,
    }
    if let Ok(before) = toml::from_str::<Before>(text) {
        let mut settings = Settings {
            set_up: true,
            ..Settings::default()
        };
        settings.speech.on = !speech_off_file;
        settings.speech.voice.name = before.voice;
        settings.speech.voice.tempo = before.tempo;
        settings.start.at_login = before.autostart;
        return Ok(settings);
    }
    let mut settings = toml::from_str(text)?;
    take_over_common(&mut settings, toml::from_str(text)?);
    Ok(settings)
}

/// Up to version 0.18 the Riggy of Claude Code had its place and its colours among those for all.
fn take_over_common(settings: &mut Settings, written: toml::Table) {
    let Some(view) = written.get("view") else {
        return;
    };
    let host = AgentProgram::HOST;
    let view_settings = &mut settings.view;
    if let Some(mascot) = view.get("mascot")
        && mascot.get("size").is_some()
        && let Ok(place) = mascot.clone().try_into::<MascotPlace>()
    {
        view_settings.agent_places.entry(host).or_insert(place);
    }
    if let Some(look) = view.get("look")
        && let Ok(mut colours) = look.clone().try_into::<AgentColours>()
    {
        let (hologram, paint) = AgentColours::usual(host);
        colours.holo_color.take_if(|colour| *colour == hologram);
        colours.paint_secondary.take_if(|colour| *colour == paint);
        if colours != AgentColours::default() {
            view_settings.agent_colors.entry(host).or_insert(colours);
        }
    }
}

#[cfg(test)]
mod tests {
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
        // Whoever has written them needs no setup, and keeps the features that were in use.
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
}
