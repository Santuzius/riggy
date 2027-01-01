//! Where the mouse pointer is while it is near the mascot. The X server does not notice it over Wayland windows, so KWin tells it, through a script that runs there as long as somebody wants to know.

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use riggy_domain::ports::Pointer;
use riggy_domain::screens::Area;
use zbus::blocking::Connection as Bus;
use zbus::blocking::connection::Builder;

use super::Outcome;
use super::screens::scale;
use super::scripts::{self, KWinScript};

/// Where the script reports to. The view needs no name on the bus: the script gets the number of its connection, which nobody has after it.
const PATH: &str = "/pointer";
/// The least time between two reports, in milliseconds.
const PAUSE: u32 = 50;
/// How many reports may fail one after the other until the script takes itself out of KWin.
const PATIENCE: u32 = 20;
/// How often to look whether KWin still runs the script; it may have been started again.
const LOOK: Duration = Duration::from_secs(20);
/// How long KWin may take to answer.
const ANSWER: Duration = Duration::from_secs(2);

/// Where the pointer was seen last, in the units of KWin.
type Seen = Arc<Mutex<Option<(i32, i32)>>>;

pub struct KWinPointer {
    /// To the thread that talks to KWin; none once it has to end.
    areas: Option<Sender<Option<Area>>>,
    thread: Option<JoinHandle<()>>,
    /// The area that is watched.
    area: Mutex<Option<Area>>,
    seen: Seen,
    /// How many pixels X11 programs draw per unit of KWin.
    scale: f64,
}

impl KWinPointer {
    /// `runtime` is Riggy's folder for files that live as long as the session.
    pub fn new(runtime: &Path) -> Self {
        let (areas, wanted) = channel();
        let seen = Seen::default();
        let scale = x11rb::connect(None).map_or(1.0, |(x11, screen)| {
            use x11rb::connection::Connection as _;
            scale(&x11, x11.setup().roots[screen].root)
        });
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let file = runtime.join(format!("pointer-{}-{id}.js", std::process::id()));
        let place = seen.clone();
        let thread = std::thread::spawn(move || {
            if let Err(err) = keep_watching(&wanted, &place, &file, scale) {
                eprintln!("riggy-view: nobody tells where the pointer is: {err}");
            }
        });
        Self {
            areas: Some(areas),
            thread: Some(thread),
            area: Mutex::default(),
            seen,
            scale,
        }
    }
}

impl Pointer for KWinPointer {
    fn is_offered(&self) -> bool {
        bus().is_ok_and(|bus| scripts::are_scripts_offered(&bus))
    }

    fn watch(&self, area: Option<Area>) {
        *self.area.lock().unwrap() = area;
        if let Some(areas) = &self.areas {
            let _ = areas.send(area);
        }
    }

    fn place(&self) -> Option<(i32, i32)> {
        let area = (*self.area.lock().unwrap())?;
        let (x, y) = (*self.seen.lock().unwrap())?;
        let pixels = |units: i32| (f64::from(units) * self.scale).round() as i32;
        let place = (pixels(x), pixels(y));
        (area.closest(place) == place).then_some(place)
    }
}

impl Drop for KWinPointer {
    /// Waits until KWin has forgotten the script, since the process may end right after this.
    fn drop(&mut self) {
        self.areas = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn bus() -> zbus::Result<Bus> {
    Builder::session()?.method_timeout(ANSWER).build()
}

/// What the script calls.
struct Reports(Seen);

#[zbus::interface(name = "io.github.santuzius.Riggy.Pointer")]
impl Reports {
    fn at(&self, x: i32, y: i32) {
        *self.0.lock().unwrap() = Some((x, y));
    }
}

/// Lets KWin run a script for the area that is wanted, until nobody wants one any more.
fn keep_watching(
    wanted: &Receiver<Option<Area>>,
    seen: &Seen,
    file: &Path,
    scale: f64,
) -> Outcome<()> {
    // Without a wish there is no need for a connection.
    let Ok(mut area) = wanted.recv() else {
        return Ok(());
    };
    let bus = Builder::session()?
        .method_timeout(ANSWER)
        .serve_at(PATH, Reports(seen.clone()))?
        .build()?;
    if !scripts::are_scripts_offered(&bus) {
        return Ok(());
    }
    let reader = bus.unique_name().ok_or("no number on the bus")?.to_string();
    loop {
        // Only the latest wish counts.
        while let Ok(next) = wanted.try_recv() {
            area = next;
        }
        *seen.lock().unwrap() = None;
        // Goes at the end of each round, so that the next one can have the same name.
        let script = area.and_then(|area| {
            let text = script_for(area, scale, &reader, &scripts::name_of(file));
            KWinScript::run(&bus, file, &text).ok()
        });
        loop {
            match wanted.recv_timeout(LOOK) {
                Ok(next) => {
                    area = next;
                    break;
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
                Err(RecvTimeoutError::Timeout) => {
                    let runs = script.as_ref().is_some_and(KWinScript::is_loaded);
                    if area.is_some() && !runs {
                        break;
                    }
                }
            }
        }
    }
}

/// Reports to `reader` where the pointer is in this area, also if it rests there already, and once when it has left it. Takes itself out of KWin when nobody answers, because a view that crashes cannot do that.
fn script_for(area: Area, scale: f64, reader: &str, name: &str) -> String {
    let units = |pixels: i32| (f64::from(pixels) / scale).round() as i32;
    let (left, right) = (units(area.x), units(area.right()));
    let (top, bottom) = (units(area.y), units(area.bottom()));
    let name = serde_json::Value::from(name);
    format!(
        r#"let near = false, last = 0, unanswered = 0;
function report() {{
    const now = Date.now(), place = workspace.cursorPos;
    const was_near = near;
    near = place.x >= {left} && place.x <= {right} && place.y >= {top} && place.y <= {bottom};
    if (!near && !was_near || near && now - last < {PAUSE}) return;
    last = now;
    if (++unanswered > {PATIENCE}) {{
        workspace.cursorPosChanged.disconnect(report);
        callDBus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting", "unloadScript", {name});
        return;
    }}
    callDBus("{reader}", "{PATH}", "io.github.santuzius.Riggy.Pointer", "At", Math.round(place.x), Math.round(place.y), () => unanswered = 0);
}}
workspace.cursorPosChanged.connect(report);
report();
"#
    )
}
