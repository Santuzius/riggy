//! The view's windows on X11 or Xwayland: what Godot has no functions for. The findings behind it are in `doc/architecture.md`.

mod backstage;
mod focus;
mod hints;
mod light;
mod pointer;
mod screens;
mod scripts;

use std::error::Error;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Surroundings};
use x11rb::protocol::xproto::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use zbus::blocking::Connection as Bus;

pub use self::backstage::{Backstage, Stay};
pub use self::focus::open_without_focus;
use self::hints::{PLACING, bring_forward, place, raise, set_hints, show_on_all_desktops};
pub use self::light::KWinLight;
pub use self::pointer::KWinPointer;
use self::screens::{is_locked, screens};
pub(crate) use self::scripts::{are_scripts_offered, run_script_for_session};
use crate::desktop::scheme;

type Outcome<T> = Result<T, Box<dyn Error>>;

/// How often the surroundings are looked at.
const WATCH: Duration = Duration::from_secs(2);

fn atom(x11: &RustConnection, name: &str) -> Outcome<u32> {
    Ok(x11.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

/// A desktop after the [window manager hints](https://specifications.freedesktop.org/wm-spec/latest/), with extras for KDE Plasma.
pub struct X11Desktop {
    surroundings: Arc<Mutex<Surroundings>>,
    /// Where KWin reads the scripts from that are run once.
    scripts: PathBuf,
    /// The connection for messages about windows, with the number of its screen.
    messenger: Option<(RustConnection, usize)>,
    /// The number of the message that places a window.
    placing: Option<u32>,
}

impl X11Desktop {
    /// `runtime` is Riggy's folder for files that live as long as the session.
    pub fn new(runtime: &std::path::Path) -> Self {
        let surroundings = Arc::new(Mutex::new(Surroundings::default()));
        let seen = Arc::downgrade(&surroundings);
        // In a thread of its own, since a desktop that hangs answers late.
        std::thread::spawn(move || {
            let x11 = x11rb::connect(None).ok();
            let bus = Bus::session().ok();
            while let Some(seen) = seen.upgrade() {
                let now = Surroundings {
                    screens: x11
                        .as_ref()
                        .and_then(|(x11, screen)| screens(x11, *screen, bus.as_ref()).ok())
                        .unwrap_or_default(),
                    locked: bus.as_ref().is_some_and(is_locked),
                    scheme: bus.as_ref().and_then(scheme),
                };
                *seen.lock().unwrap() = now;
                drop(seen);
                std::thread::sleep(WATCH);
            }
        });
        let messenger = x11rb::connect(None).ok();
        let placing = messenger
            .as_ref()
            .and_then(|(x11, _)| atom(x11, PLACING).ok());
        Self {
            surroundings,
            scripts: runtime.into(),
            messenger,
            placing,
        }
    }
}

impl X11Desktop {
    fn keep(&self, window: u32, is_bubble: bool) {
        let script = self.scripts.join(format!("all-desktops-{window}.js"));
        std::thread::spawn(move || {
            if let Err(err) = set_hints(window, is_bubble) {
                eprintln!("riggy-view: the window manager gets no hints: {err}");
            }
            // Only KWin offers this.
            let _ = show_on_all_desktops(&script);
        });
    }
}

impl WindowManager for X11Desktop {
    fn keep_as_mascot(&self, window: u32) {
        self.keep(window, false);
    }

    fn keep_as_bubble(&self, window: u32) {
        self.keep(window, true);
    }

    fn place(&self, window: u32, area: Area) {
        if let (Some((x11, screen)), Some(kind)) = (&self.messenger, self.placing)
            && let Err(err) = place(x11, *screen, kind, window, area)
        {
            eprintln!("riggy-view: the window stays where it is: {err}");
        }
    }

    fn raise(&self, window: u32) {
        if let Some((x11, screen)) = &self.messenger
            && let Err(err) = raise(x11, *screen, window)
        {
            eprintln!("riggy-view: the window stays below others: {err}");
        }
    }

    fn bring_forward(&self, window: u32) {
        if let Some((x11, screen)) = &self.messenger
            && let Err(err) = bring_forward(x11, *screen, window)
        {
            eprintln!("riggy-view: the window stays behind others: {err}");
        }
    }

    fn surroundings(&self) -> Surroundings {
        self.surroundings.lock().unwrap().clone()
    }
}
