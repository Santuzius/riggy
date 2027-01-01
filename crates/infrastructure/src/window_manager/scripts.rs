//! Small scripts for KWin. They are handed over in a file that is gone right after that, and nothing is installed: KWin forgets them when it is told to, or when it ends.

use std::path::Path;
use std::time::Duration;

use zbus::blocking::Connection as Bus;
use zbus::blocking::connection::Builder;
use zbus::message::Message;
use zbus::zvariant::DynamicType;

use super::Outcome;

/// How long KWin gets to read and run a script.
const START: Duration = Duration::from_millis(500);
/// How long KWin may take to answer.
const ANSWER: Duration = Duration::from_secs(5);

/// A script that KWin runs. Goes with this value.
pub(super) struct KWinScript {
    bus: Bus,
    name: String,
}

impl KWinScript {
    /// Runs `text`. Its name in KWin is that of `file`, which nobody else may use.
    pub fn run(bus: &Bus, file: &Path, text: &str) -> Outcome<Self> {
        file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
        std::fs::write(file, text)?;
        let name = name_of(file);
        let script = Self {
            bus: bus.clone(),
            name: name.clone(),
        };
        let started = call(bus, "loadScript", &(&name, &name)).and_then(|_| {
            // Runs every loaded script that does not run yet. Not the script's own `run`: KWin numbers scripts by how many are loaded, so after one has been unloaded two can have the same number, and the wrong one would be asked.
            call(bus, "start", &())
        });
        // KWin reads the file after its answer.
        std::thread::sleep(START);
        std::fs::remove_file(file)?;
        started?;
        Ok(script)
    }

    pub fn is_loaded(&self) -> bool {
        call(&self.bus, "isScriptLoaded", &self.name)
            .is_ok_and(|answer| answer.body().deserialize().unwrap_or(false))
    }
}

/// Runs `text` under this name, in place of the script that had it before, until KWin ends. The file stays, since KWin reads it at some time later. An error where there is no KWin.
pub fn run_script_for_session(name: &str, file: &Path, text: &str) -> Outcome<()> {
    let bus = Builder::session()?.method_timeout(ANSWER).build()?;
    call(&bus, "unloadScript", &name)?;
    crate::files::replace(file, text)?;
    call(&bus, "loadScript", &(&*name_of(file), name))?;
    call(&bus, "start", &())?;
    Ok(())
}

impl Drop for KWinScript {
    fn drop(&mut self) {
        let _ = call(&self.bus, "unloadScript", &self.name);
    }
}

/// What a script is called in KWin that is handed over in this file.
pub(super) fn name_of(file: &Path) -> String {
    file.to_string_lossy().into_owned()
}

/// Whether the window manager is one that runs scripts.
pub fn are_scripts_offered(bus: &Bus) -> bool {
    call(bus, "isScriptLoaded", &"riggy").is_ok()
}

fn call(
    bus: &Bus,
    method: &str,
    values: &(impl serde::Serialize + DynamicType),
) -> zbus::Result<Message> {
    bus.call_method(
        Some("org.kde.KWin"),
        "/Scripting",
        Some("org.kde.kwin.Scripting"),
        method,
        values,
    )
}
