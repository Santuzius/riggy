//! The window of the agent browser: it starts minimised and comes to the front only when the user is to see a page.
//!
//! DevTools can minimise the window everywhere, but not before it has appeared in front once, and on KDE Plasma they cannot bring it back: KWin refuses that to a program the user is not working with. There a script in KWin does both. It is loaded for the session and never installed.

use std::path::Path;
use std::time::{Duration, Instant};

use serde_json::json;
use zbus::blocking::Connection as Bus;

use super::WINDOW;
use super::port::{Port, Target};
use crate::web_pages::devtools::DevTools;
use crate::window_manager::{are_scripts_offered, run_script_for_session};

/// How long the first window of a started browser may take.
const APPEARANCE: Duration = Duration::from_secs(5);
/// DevTools list a tab a moment before its window appears, and a window cannot be minimised before.
const SETTLED: Duration = Duration::from_millis(300);
const PATIENCE: Duration = Duration::from_secs(5);

/// Vivaldi asks for attention with every new tab, also with those in the background, and the taskbar would highlight it each time an agent opens a page.
const SCRIPT: &str = r#"
const isOwn = window => String(window.resourceClass) === "NAME";
const prepare = window => {
    window.demandsAttentionChanged.connect(() => {
        if (window.minimized && window.demandsAttention) window.demandsAttention = false;
    });
    window.skipTaskbar = HIDDEN;
};
let toMinimise = MINIMISE;
workspace.windowAdded.connect(window => {
    if (!isOwn(window)) return;
    prepare(window);
    if (toMinimise) window.minimized = true;
    toMinimise = false;
});
for (const window of workspace.windowList().filter(isOwn)) {
    prepare(window);
    if (SHOW) {
        if (!window.onAllDesktops) window.desktops = [workspace.currentDesktop];
        window.minimized = false;
        workspace.activeWindow = window;
    }
}
"#;

/// Lets KWin minimise the next window or show the present ones, and keep them out of the taskbar if they are hidden. An error on other desktops.
pub(super) fn prepared(
    cache: &Path,
    is_hidden: bool,
    minimise: bool,
    show: bool,
) -> Result<(), String> {
    let script = SCRIPT
        .replace("NAME", WINDOW)
        .replace("HIDDEN", &is_hidden.to_string())
        .replace("MINIMISE", &minimise.to_string())
        .replace("SHOW", &show.to_string());
    run_script_for_session(WINDOW, &cache.join("window.js"), &script).map_err(|err| err.to_string())
}

/// Whether the window can be kept out of the taskbar, which only KWin does.
pub(super) fn can_be_hidden() -> bool {
    Bus::session().is_ok_and(|bus| are_scripts_offered(&bus))
}

/// Returns when the first window is there, minimised `by_desktop` or else by DevTools at this address.
pub(super) fn settled(port: Port, devtools: &str, by_desktop: bool) {
    let until = Instant::now() + APPEARANCE;
    let page = loop {
        let pages = port.pages().unwrap_or_default();
        if let Some(page) = pages.into_iter().next() {
            break page;
        }
        if Instant::now() >= until {
            return;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    std::thread::sleep(SETTLED);
    if !by_desktop {
        set(devtools, &page, "minimized");
    }
}

/// Minimises the window of a tab (`minimized`) or brings it back (`normal`), if that is possible. A window that stays where it is does no harm.
pub(super) fn set(devtools: &str, page: &Target, state: &str) {
    let Ok(devtools) = DevTools::over_socket(devtools) else {
        return;
    };
    let call = |method, parameters| devtools.call(None, method, parameters, PATIENCE);
    let target = json!({ "targetId": page.id });
    let Ok(window) = call("Browser.getWindowForTarget", target) else {
        return;
    };
    // A maximised window would shrink with "normal".
    let is_minimised = window["bounds"]["windowState"] == "minimized";
    if is_minimised != (state == "minimized") {
        let bounds = json!({ "windowId": window["windowId"], "bounds": { "windowState": state } });
        let _ = call("Browser.setWindowBounds", bounds);
    }
}
