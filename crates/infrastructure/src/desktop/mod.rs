//! The user's desktop: its colours and its programs.

pub mod autostart;
pub mod old_kwin_script;

use std::path::PathBuf;
use std::process::Command;

use riggy_domain::ports::Desktop;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

use crate::processes::child::start_detached;

/// A desktop after the freedesktop.org standards.
pub struct FreeDesktop {
    /// None without a session bus.
    bus: Option<Connection>,
    settings_file: PathBuf,
}

impl FreeDesktop {
    pub fn new(settings_file: PathBuf) -> Self {
        Self {
            bus: Connection::session().ok(),
            settings_file,
        }
    }
}

impl Desktop for FreeDesktop {
    /// The [settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html) answers 1 for dark, 2 for light and 0 for no preference.
    fn dark(&self) -> bool {
        let scheme = self.bus.as_ref().and_then(|bus| {
            let answer = bus.call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Settings"),
                "ReadOne",
                &("org.freedesktop.appearance", "color-scheme"),
            );
            let value: OwnedValue = answer.ok()?.body().deserialize().ok()?;
            u32::try_from(value).ok()
        });
        scheme == Some(1)
    }

    fn open_settings(&self) {
        if let Err(err) = start_detached(Command::new("xdg-open").arg(&self.settings_file)) {
            eprintln!("riggy: cannot open {}: {err}", self.settings_file.display());
        }
    }
}
