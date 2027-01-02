//! The user's files in `~/.config/riggy/`: `settings.toml`, written by Riggy, and the word lists, written by the user: `words.toml` for the large voice model and `words_small.toml` for the small one.

use std::fmt::Display;
use std::io;
use std::path::PathBuf;

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::look::AgentColours;
use riggy_domain::ports::SettingsStore;
use riggy_domain::settings::{MascotPlace, Settings, VoiceModel, WordChange, Words};
use serde::{Deserialize, Serialize};
use toml_edit::DocumentMut;

use super::replace;

const NEW_WORDS: &str = include_str!("../words.toml");
/// Those for the large voice model and for the small one.
const DEFAULT_WORDS: &str = include_str!("../default_words.toml");
const DEFAULT_WORDS_SMALL: &str = include_str!("../default_words_small.toml");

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

    fn export(&self, settings: &Settings, file: &str) -> Result<(), String> {
        let exported = Exported {
            settings,
            words: self.words(VoiceModel::Large),
            words_small: self.words(VoiceModel::Small),
        };
        toml::to_string(&exported)
            .map_err(io::Error::other)
            .and_then(|text| std::fs::write(file, text))
            .map_err(|err| format!("cannot write {file}: {err}"))
    }

    fn import(&self, file: &str) -> Result<Settings, String> {
        let fault = |err: &dyn Display| format!("cannot read {file}: {err}");
        let text = std::fs::read_to_string(file).map_err(|err| fault(&err))?;
        let Written {
            settings,
            words,
            words_small,
        } = toml::from_str(&text).map_err(|err| fault(&err))?;
        let settings = toml::to_string(&settings).map_err(|err| fault(&err))?;
        let settings = stored_settings(&settings, false).map_err(|err| fault(&err))?;
        for (model, words) in [(VoiceModel::Large, words), (VoiceModel::Small, words_small)] {
            for (language, words) in words {
                for (written, spoken) in words {
                    let change = WordChange {
                        language,
                        written,
                        spoken: Some(spoken),
                    };
                    self.change_word(model, &change)?;
                }
            }
        }
        Ok(settings.usable())
    }
}

/// The settings and the user's own words in one file.
#[derive(Serialize)]
struct Exported<'a> {
    settings: &'a Settings,
    words: Words,
    words_small: Words,
}

/// The same as it is read, perhaps written by an older version.
#[derive(Deserialize)]
struct Written {
    settings: toml::Table,
    #[serde(default)]
    words: Words,
    #[serde(default)]
    words_small: Words,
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
mod tests;
