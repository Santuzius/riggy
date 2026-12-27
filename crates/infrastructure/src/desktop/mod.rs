//! The user's desktop: its colours and its programs.

pub mod autostart;
pub mod old_kwin_script;

use riggy_domain::ports::Desktop;
use riggy_domain::screens::Scheme;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedValue;

/// A desktop after the freedesktop.org standards.
pub struct FreeDesktop {
    /// None without a session bus.
    bus: Option<Connection>,
}

impl FreeDesktop {
    pub fn new() -> Self {
        Self {
            bus: Connection::session().ok(),
        }
    }
}

impl Default for FreeDesktop {
    fn default() -> Self {
        Self::new()
    }
}

impl Desktop for FreeDesktop {
    fn dark(&self) -> bool {
        self.bus.as_ref().and_then(scheme) == Some(Scheme::Dark)
    }
}

/// The [settings portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Settings.html) answers 1 for dark, 2 for light and 0 for no preference.
pub(crate) fn scheme(bus: &Connection) -> Option<Scheme> {
    let answer = bus.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "ReadOne",
        &("org.freedesktop.appearance", "color-scheme"),
    );
    let value: OwnedValue = answer.ok()?.body().deserialize().ok()?;
    match u32::try_from(value).ok()? {
        1 => Some(Scheme::Dark),
        2 => Some(Scheme::Light),
        _ => None,
    }
}
