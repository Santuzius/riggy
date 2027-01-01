//! Lets the agent browser draw its page although its window is minimised. Desktops with Wayland draw minimised windows not at all, so pages stand still there and no picture of them can be taken. In KWin the window goes to where nobody sees it for as long as an agent uses it: outside the screen, below all others and transparent. It never becomes the active one.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zbus::blocking::Connection as Bus;
use zbus::blocking::connection::Builder;

use super::Outcome;
use super::scripts::KWinScript;

/// How long the window stays there after its last use, since the next one often follows at once.
const STAY: Duration = Duration::from_secs(8);
const LOOK: Duration = Duration::from_secs(1);
/// After this long it goes there anew.
const RENEWED: Duration = Duration::from_secs(10 * 60);
/// How long the script stays loaded after the window has gone back, since it makes the window visible again a second later.
const FADED: Duration = Duration::from_millis(1200);
/// How long KWin may take to answer.
const ANSWER: Duration = Duration::from_secs(3);

/// Moves the window away if it is minimised, and back as soon as it is minimised again or somebody brings it to the front. If Riggy has crashed meanwhile, it goes back by itself.
///
/// A window that goes back minimised stays transparent for a second: KWin shows how it shrinks, and it would flash up for a moment.
const LEAVE: &str = r#"
const isOwn = window => String(window.resourceClass).toLowerCase() === "NAME";
const away = new Map();
const faded = new Map();
const appear = window => {
    if (!faded.has(window)) return;
    window.opacity = faded.get(window);
    faded.delete(window);
};
const shrunk = new QTimer();
shrunk.singleShot = true;
shrunk.interval = 1000;
shrunk.timeout.connect(() => { for (const window of [...faded.keys()]) appear(window); });
const back = window => {
    const place = away.get(window);
    if (!place) return;
    away.delete(window);
    window.frameGeometry = place.geometry;
    faded.set(window, place.opacity);
    if (window.minimized) shrunk.start(); else appear(window);
    window.keepBelow = place.keepBelow;
    window.skipSwitcher = place.skipSwitcher;
};
const limit = new QTimer();
limit.singleShot = true;
limit.interval = 900000;
limit.timeout.connect(() => { for (const window of [...away.keys()]) window.minimized = true; });
limit.start();
workspace.windowActivated.connect(window => { if (!window) return; back(window); appear(window); });
for (const window of workspace.windowList()) {
    if (!isOwn(window) || !window.minimized) continue;
    const place = window.frameGeometry;
    away.set(window, { geometry: { x: place.x, y: place.y, width: place.width, height: place.height }, opacity: window.opacity || 1, keepBelow: window.keepBelow, skipSwitcher: window.skipSwitcher });
    window.minimizedChanged.connect(() => { if (window.minimized) back(window); });
    window.demandsAttentionChanged.connect(() => { if (away.has(window) && window.demandsAttention) window.demandsAttention = false; });
    window.keepBelow = true;
    window.skipSwitcher = true;
    window.opacity = 0;
    const all = workspace.virtualScreenGeometry;
    window.frameGeometry = { x: all.x + all.width + 10000, y: place.y, width: place.width, height: place.height };
    window.minimized = false;
    window.demandsAttention = false;
}
"#;
/// Minimises it where it is still away, which brings it back.
const RETURN: &str = r#"
for (const window of workspace.windowList()) {
    if (String(window.resourceClass).toLowerCase() === "NAME" && window.opacity === 0 && !window.minimized) window.minimized = true;
}
"#;

/// Cheap to clone; all clones share the same window.
#[derive(Clone)]
pub struct Backstage {
    state: Arc<Mutex<State>>,
    scripts: PathBuf,
    /// The class of the browser's window.
    window: String,
    front: Arc<Mutex<()>>,
}

#[derive(Default)]
struct State {
    users: usize,
    last_use: Option<Instant>,
    /// The script that keeps the window there. It has to stay loaded, since it knows the way back.
    script: Option<(Bus, KWinScript, Instant)>,
    /// Somebody looks when it is no longer used.
    is_watched: bool,
    /// Another desktop, where nothing can be done.
    is_impossible: bool,
}

/// The window is drawn as long as this lives.
pub struct Stay(Backstage);

impl Backstage {
    /// `runtime` is Riggy's folder for files that live as long as the session.
    pub fn new(runtime: &Path, window: &str) -> Self {
        Self {
            state: Arc::default(),
            scripts: runtime.into(),
            window: window.to_lowercase(),
            front: Arc::default(),
        }
    }

    /// To be held by whoever needs a tab in front of all others.
    pub fn front(&self) -> &Mutex<()> {
        &self.front
    }

    /// Lets the window be drawn, if this desktop allows that. A window that the user has open stays as it is.
    pub fn entered(&self) -> Stay {
        let mut state = self.state.lock().unwrap();
        state.users += 1;
        // In time before the window would go back by itself.
        if state
            .script
            .as_ref()
            .is_some_and(|(.., since)| since.elapsed() >= RENEWED)
        {
            self.back(&mut state);
        }
        if state.script.is_none() && !state.is_impossible {
            match self.left() {
                Ok(script) => {
                    state.script = Some(script);
                    if !std::mem::replace(&mut state.is_watched, true) {
                        self.return_when_unused();
                    }
                }
                Err(_) => state.is_impossible = true,
            }
        }
        Stay(self.clone())
    }

    fn left(&self) -> Outcome<(Bus, KWinScript, Instant)> {
        let bus = Builder::session()?.method_timeout(ANSWER).build()?;
        let script = self.run(&bus, "backstage", LEAVE)?;
        Ok((bus, script, Instant::now()))
    }

    fn run(&self, bus: &Bus, name: &str, script: &str) -> Outcome<KWinScript> {
        let file = self
            .scripts
            .join(format!("{name}-{}.js", std::process::id()));
        KWinScript::run(bus, &file, &script.replace("NAME", &self.window))
    }

    fn return_when_unused(&self) {
        let backstage = self.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(LOOK);
                let mut state = backstage.state.lock().unwrap();
                let is_unused =
                    state.users == 0 && state.last_use.is_none_or(|last| last.elapsed() >= STAY);
                if is_unused {
                    backstage.back(&mut state);
                    state.is_watched = false;
                    return;
                }
            }
        });
    }

    fn back(&self, state: &mut State) {
        if let Some((bus, script, _)) = state.script.take() {
            let returned = self.run(&bus, "backstage-return", RETURN);
            std::thread::sleep(FADED);
            drop(script);
            if let Err(err) = returned {
                eprintln!("riggy: the agent browser's window stays away: {err}");
            }
        }
    }

    /// Brings the window back for good, before Riggy ends.
    pub fn end(&self) {
        let mut state = self.state.lock().unwrap();
        state.is_impossible = true;
        self.back(&mut state);
    }
}

impl Drop for Stay {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.users -= 1;
        state.last_use = Some(Instant::now());
    }
}
