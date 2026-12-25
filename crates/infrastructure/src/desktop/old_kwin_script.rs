//! The KWin script of Riggy 0.1, which placed its window. It would take hold of the mascot too, so it goes when the core starts.

use std::path::Path;
use std::process::{Command, Stdio};

use zbus::blocking::Connection;

/// Its entry in `kwinrc`, in the group `Plugins`.
const KEY: &str = "riggyEnabled";

/// Removes the script's copy in `data`, the desktop's folder for data, and its entry in `config`, the one for settings, and ends it if it runs. Without either it does nothing.
pub fn remove(config: &Path, data: &Path) {
    let copy = data.join("kwin/scripts/riggy");
    let is_copy = std::fs::read_to_string(copy.join("metadata.json"))
        .is_ok_and(|text| text.contains("\"Id\": \"riggy\""));
    if is_copy && let Err(err) = std::fs::remove_dir_all(&copy) {
        eprintln!("riggy: cannot remove {}: {err}", copy.display());
    }
    let is_entered = std::fs::read_to_string(config.join("kwinrc")).is_ok_and(|text| {
        text.lines()
            .any(|line| line.split('=').next().map(str::trim) == Some(KEY))
    });
    if is_entered {
        // KDE's own tool keeps the file's other entries and locks it meanwhile.
        let removed = Command::new("kwriteconfig6")
            .args([
                "--file", "kwinrc", "--group", "Plugins", "--key", KEY, "--delete",
            ])
            .stdout(Stdio::null())
            .status();
        if !removed.is_ok_and(|status| status.success()) {
            eprintln!("riggy: cannot remove {KEY} from kwinrc");
        }
    }
    if (is_copy || is_entered)
        && let Ok(bus) = Connection::session()
    {
        let _ = bus.call_method(
            Some("org.kde.KWin"),
            "/Scripting",
            Some("org.kde.kwin.Scripting"),
            "unloadScript",
            &"riggy",
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_own_script_is_removed() {
        let folder = std::env::temp_dir().join(format!("riggy-kwin-{}", std::process::id()));
        let script = folder.join("kwin/scripts/riggy");
        std::fs::create_dir_all(&script).unwrap();
        std::fs::write(
            script.join("metadata.json"),
            r#"{"KPlugin": {"Id": "other"}}"#,
        )
        .unwrap();
        remove(&folder, &folder);
        assert!(script.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
