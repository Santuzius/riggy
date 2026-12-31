//! The user's files in `~/.config/riggy/`: `settings.toml`, written by Riggy, and `words.toml`, written by the user.

use std::fmt::Display;
use std::io;
use std::path::{Path, PathBuf};

use riggy_domain::ports::SettingsStore;
use riggy_domain::settings::{Settings, WordChange, Words};
use serde::Deserialize;
use toml_edit::DocumentMut;

const NEW_WORDS: &str = include_str!("words.toml");
const DEFAULT_WORDS: &str = include_str!("default_words.toml");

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

    fn words_file(&self) -> PathBuf {
        self.folder.join("words.toml")
    }
}

impl SettingsStore for SettingsFiles {
    fn settings(&self) -> Result<Settings, String> {
        let file = self.settings_file();
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Settings::default()),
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

    fn words(&self) -> Words {
        let file = self.words_file();
        match std::fs::read_to_string(&file) {
            Ok(text) => toml::from_str(&text).unwrap_or_else(|err| {
                eprintln!("riggy: {}: {err}", file.display());
                Words::new()
            }),
            Err(_) => {
                // A link whose target is away for the moment stays.
                if !file.is_symlink() {
                    let _ = replace(&file, NEW_WORDS);
                }
                Words::new()
            }
        }
    }

    fn default_words(&self) -> Words {
        toml::from_str(DEFAULT_WORDS).unwrap_or_else(|err| {
            eprintln!("riggy: the default word list: {err}");
            Words::new()
        })
    }

    fn change_word(&self, change: &WordChange) -> Result<(), String> {
        let mut file = self.words_file();
        if file.is_symlink() {
            // The list may be kept elsewhere: the target changes, and the link stays.
            file = std::fs::canonicalize(&file)
                .map_err(|err| format!("Cannot change {}: {err}", file.display()))?;
        }
        let fault = |err: &dyn Display| format!("Cannot change {}: {err}", file.display());
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == io::ErrorKind::NotFound => NEW_WORDS.into(),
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
        settings.speech.voice = before.voice;
        settings.speech.tempo = before.tempo;
        settings.start.at_login = before.autostart;
        return Ok(settings);
    }
    toml::from_str(text)
}

/// Writes the file in one step, so that a crash or a full disk leaves the old one.
fn replace(file: &Path, text: &str) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("toml.new");
    std::fs::write(&new, text)?;
    std::fs::rename(new, file)
}

#[cfg(test)]
mod tests {
    use riggy_domain::language::Language;
    use riggy_domain::settings::{Bubbles, View};

    use super::*;

    /// A store in a folder of its own for each test.
    fn store(test: &str) -> SettingsFiles {
        let folder = std::env::temp_dir().join(format!("riggy-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        SettingsFiles::new(folder)
    }

    #[test]
    fn settings_come_back_as_they_were_kept() {
        let store = store("kept");
        assert_eq!(store.settings(), Ok(Settings::default()));
        let mut settings = Settings::default();
        settings.speech.languages.push(Language::French);
        settings.view.shown = View::Window;
        store.keep(&settings).unwrap();
        assert_eq!(store.settings(), Ok(settings));
        std::fs::remove_dir_all(store.folder).unwrap();
    }

    #[test]
    fn values_that_cannot_work_are_replaced() {
        let store = store("usable");
        std::fs::create_dir_all(&store.folder).unwrap();
        let text = "[speech]\ntempo = 0.0\npause = -1.0\nlanguages = []\nnoise = { radio = 7, intercom = nan }\nstrength = { tinny = 0, radio_strong = 9, hologram = nan }\ndimming = 3\n";
        std::fs::write(store.settings_file(), text).unwrap();
        let speech = store.settings().unwrap().speech;
        // Whoever has written them needs no setup.
        assert!(store.settings().unwrap().set_up);
        assert_eq!((speech.tempo, speech.pause), (0.5, 0.0));
        assert_eq!(speech.languages, Settings::default().speech.languages);
        assert_eq!((speech.noise.radio, speech.noise.intercom), (1.0, 0.6));
        let strength = speech.strength;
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
        assert_eq!(settings.speech.voice, "ryan");
        assert_eq!(settings.speech.tempo, 1.5);
        assert!(settings.start.at_login);
        assert!(!settings.speech.on);
        assert_eq!(settings.view, Settings::default().view);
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
    fn the_default_word_list_can_be_read() {
        assert!(toml::from_str::<Words>(DEFAULT_WORDS).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_word_list_changes_where_it_is_kept() {
        let store = store("linked");
        let kept = store.folder.join("elsewhere.toml");
        std::fs::create_dir_all(&store.folder).unwrap();
        std::os::unix::fs::symlink(&kept, store.words_file()).unwrap();
        let change = WordChange {
            language: Language::English,
            written: "nginx".into(),
            spoken: Some("engine X".into()),
        };
        // While the target is away, nothing takes the place of the link.
        assert!(store.words().is_empty());
        assert!(store.change_word(&change).is_err());
        assert!(store.words_file().is_symlink());

        std::fs::write(&kept, NEW_WORDS).unwrap();
        store.change_word(&change).unwrap();
        assert!(store.words_file().is_symlink());
        assert!(!kept.is_symlink());
        assert_eq!(store.words()[&Language::English]["nginx"], "engine X");
        std::fs::remove_dir_all(store.folder).unwrap();
    }

    #[test]
    fn the_word_list_starts_with_an_explanation() {
        let store = store("words");
        assert!(store.words().is_empty());
        std::fs::write(
            store.words_file(),
            format!("{NEW_WORDS}\nnginx = \"Engine X\""),
        )
        .unwrap();
        assert_eq!(store.words()[&Language::German]["nginx"], "Engine X");

        let change = |language, written: &str, spoken: Option<&str>| {
            let (written, spoken) = (written.into(), spoken.map(Into::into));
            store
                .change_word(&WordChange {
                    language,
                    written,
                    spoken,
                })
                .unwrap();
        };
        change(Language::French, "l'API v2", Some("l'A P I"));
        change(Language::German, "nginx", None);
        let words = store.words();
        assert_eq!(words[&Language::French]["l'API v2"], "l'A P I");
        assert!(words[&Language::German].is_empty());
        // The user's own remarks stay.
        let text = std::fs::read_to_string(store.words_file()).unwrap();
        assert!(text.starts_with("# How Riggy"));
        std::fs::remove_dir_all(store.folder).unwrap();
    }
}
