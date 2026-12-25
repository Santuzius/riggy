//! Starting Riggy with the desktop session: an entry in `~/.config/autostart/`, after the [Autostart specification](https://specifications.freedesktop.org/autostart-spec/latest/).

use std::io;
use std::path::PathBuf;

use riggy_domain::ports::Autostart;

/// Riggy's entry in the start menu; the one for autostart is a copy of it.
const ENTRY: &str = include_str!("../../../../assets/riggy.desktop");

pub struct AutostartEntry {
    file: PathBuf,
    entry: String,
}

impl AutostartEntry {
    /// `folder` holds the entries of the session, `app_image` is the file Riggy was started from if it is one: nothing of that name is in `PATH`.
    pub fn new(folder: PathBuf, app_image: Option<PathBuf>) -> Self {
        let entry = match app_image {
            Some(file) => ENTRY.replace(
                "Exec=riggy\n",
                &format!("Exec={}\n", quoted(&file.to_string_lossy())),
            ),
            None => ENTRY.into(),
        };
        Self {
            file: folder.join("riggy.desktop"),
            entry,
        }
    }
}

impl Autostart for AutostartEntry {
    fn set(&self, on: bool) -> Result<(), String> {
        let result = if on {
            self.file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&self.file, &self.entry))
        } else {
            match std::fs::remove_file(&self.file) {
                Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
                result => result,
            }
        };
        result.map_err(|err| {
            format!(
                "cannot change the autostart entry {}: {err}",
                self.file.display()
            )
        })
    }
}

/// `argument` as the [Exec key](https://specifications.freedesktop.org/desktop-entry-spec/latest/exec-variables.html) wants it: quoted, and escaped once more like every string of an entry.
fn quoted(argument: &str) -> String {
    let mut quoted = String::from("\"");
    for character in argument.chars() {
        match character {
            '\\' => quoted.push_str("\\\\\\\\"),
            '"' | '`' | '$' => {
                quoted.push_str("\\\\");
                quoted.push(character);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(character),
        }
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_entry_comes_and_goes() {
        let folder = std::env::temp_dir().join(format!("riggy-autostart-{}", std::process::id()));
        let entry = AutostartEntry::new(folder.clone(), None);
        entry.set(false).unwrap();
        entry.set(true).unwrap();
        let file = folder.join("riggy.desktop");
        assert!(
            std::fs::read_to_string(&file)
                .unwrap()
                .contains("\nExec=riggy\n")
        );
        entry.set(false).unwrap();
        assert!(!file.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn an_app_image_is_started_by_its_path() {
        let entry = AutostartEntry::new("/a".into(), Some("/my apps/100% $Riggy.AppImage".into()));
        assert!(
            entry
                .entry
                .contains("\nExec=\"/my apps/100%% \\\\$Riggy.AppImage\"\n")
        );
    }
}
