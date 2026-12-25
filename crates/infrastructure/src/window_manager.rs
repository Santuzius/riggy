//! The mascot's window on X11 or Xwayland: what Godot has no functions for. The findings behind it are in `doc/architecture.md`.

use std::error::Error;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Screen, Surroundings};
use x11rb::connection::Connection as _;
use x11rb::properties::{AspectRatio, WmSizeHints};
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::res::{ClientIdMask, ClientIdSpec, ConnectionExt as _};
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt as _, EventMask,
    Gravity, PropMode,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use zbus::blocking::Connection as Bus;

type Outcome<T> = Result<T, Box<dyn Error>>;

/// How often the surroundings are looked at.
const WATCH: Duration = Duration::from_secs(2);

/// How long a window manager may take to show a new window.
const WINDOW_START: Duration = Duration::from_secs(20);

/// Lets the first window of this process appear without taking the keyboard focus. Must run before it is opened.
pub fn open_without_focus() {
    if let Err(err) = watch_for_window() {
        eprintln!("riggy-view: the window may take the focus: {err}");
    }
}

/// Marks this process's window as soon as it exists as one the user has not asked for just now ("user time 0").
fn watch_for_window() -> Outcome<()> {
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    let user_time = atom(&x11, "_NET_WM_USER_TIME")?;
    let watch = ChangeWindowAttributesAux::new().event_mask(EventMask::SUBSTRUCTURE_NOTIFY);
    x11.change_window_attributes(root, &watch)?.check()?;
    std::thread::spawn(move || -> Option<()> {
        let mut own = None;
        loop {
            match x11.wait_for_event().ok()? {
                Event::CreateNotify(event) if is_own(&x11, event.window) => {
                    x11.change_property32(
                        PropMode::REPLACE,
                        event.window,
                        user_time,
                        AtomEnum::CARDINAL,
                        &[0],
                    )
                    .ok()?;
                    x11.flush().ok()?;
                    own = Some(event.window);
                }
                Event::MapNotify(event) if own == Some(event.window) => return None,
                _ => {}
            }
        }
    });
    Ok(())
}

/// The window belongs to this process.
fn is_own(x11: &RustConnection, window: u32) -> bool {
    let spec = ClientIdSpec {
        client: window,
        mask: ClientIdMask::LOCAL_CLIENT_PID,
    };
    let answer = x11.res_query_client_ids(&[spec]).ok();
    let ids = answer.and_then(|answer| answer.reply().ok());
    ids.is_some_and(|ids| {
        ids.ids
            .iter()
            .any(|id| id.value.first() == Some(&std::process::id()))
    })
}

fn atom(x11: &RustConnection, name: &str) -> Outcome<u32> {
    Ok(x11.intern_atom(false, name.as_bytes())?.reply()?.atom)
}

/// A desktop after the [window manager hints](https://specifications.freedesktop.org/wm-spec/latest/), with extras for KDE Plasma.
pub struct X11Desktop {
    surroundings: Arc<Mutex<Surroundings>>,
    /// Where KWin reads the script from that is run once.
    script: PathBuf,
    /// The connection for moving windows, with the number of its screen.
    mover: Option<(RustConnection, usize)>,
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
                };
                *seen.lock().unwrap() = now;
                drop(seen);
                std::thread::sleep(WATCH);
            }
        });
        Self {
            surroundings,
            script: runtime.join("all-desktops.js"),
            mover: x11rb::connect(None).ok(),
        }
    }
}

impl WindowManager for X11Desktop {
    fn keep_as_mascot(&self, window: u32) {
        let script = self.script.clone();
        std::thread::spawn(move || {
            if let Err(err) = set_hints(window) {
                eprintln!("riggy-view: the window manager gets no hints: {err}");
            }
            // Only KWin offers this.
            let _ = show_on_all_desktops(&script);
        });
    }

    fn keep_format(&self, window: u32, format: (u32, u32)) {
        if let Some((x11, _)) = &self.mover
            && let Err(err) = keep_format(x11, window, format)
        {
            eprintln!("riggy-view: the window can get any format: {err}");
        }
    }

    fn place(&self, window: u32, area: Area) {
        if let Some((x11, screen)) = &self.mover
            && let Err(err) = place(x11, *screen, window, area)
        {
            eprintln!("riggy-view: the window stays where it is: {err}");
        }
    }

    fn surroundings(&self) -> Surroundings {
        self.surroundings.lock().unwrap().clone()
    }
}

/// The mask of messages to the window manager.
fn to_manager() -> EventMask {
    EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY
}

/// Adds the format to the hints that Godot has given its window.
fn keep_format(x11: &RustConnection, window: u32, (width, height): (u32, u32)) -> Outcome<()> {
    let ratio = AspectRatio::new(width.cast_signed(), height.cast_signed());
    let mut hints = WmSizeHints::get_normal_hints(x11, window)?
        .reply()?
        .unwrap_or_default();
    hints.aspect = Some((ratio, ratio));
    hints.set_normal_hints(x11, window)?.check()?;
    Ok(())
}

fn place(x11: &RustConnection, screen: usize, window: u32, area: Area) -> Outcome<()> {
    const STATIC_GRAVITY: u32 = 10;
    const ALL_VALUES: u32 = 0b1111 << 8;
    /// Window managers correct what programs ask for, such as places beyond the edge, but not what the user wants.
    const USER: u32 = 2 << 12;
    let numbers = [area.x, area.y, area.width, area.height].map(i32::cast_unsigned);
    let [x, y, width, height] = numbers;
    let data = [STATIC_GRAVITY | ALL_VALUES | USER, x, y, width, height];
    let kind = atom(x11, "_NET_MOVERESIZE_WINDOW")?;
    let message = ClientMessageEvent::new(32, window, kind, data);
    let root = x11.setup().roots[screen].root;
    x11.send_event(false, root, to_manager(), message)?;
    x11.flush()?;
    Ok(())
}

fn set_hints(window: u32) -> Outcome<()> {
    const ADD: u32 = 1;
    const PROGRAM: u32 = 1;
    const ALL_DESKTOPS: u32 = 0xFFFF_FFFF;
    let (x11, screen) = x11rb::connect(None)?;
    let root = x11.setup().roots[screen].root;
    // The window manager listens to these messages only once the window has appeared.
    let started = std::time::Instant::now();
    while x11.get_window_attributes(window)?.reply()?.map_state
        != x11rb::protocol::xproto::MapState::VIEWABLE
    {
        if started.elapsed() > WINDOW_START {
            return Err("the window does not appear".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    // Without it the server empties the window with every new size, and it stays empty until Godot has renewed its swapchain.
    let keep = ChangeWindowAttributesAux::new().bit_gravity(Gravity::CENTER);
    x11.change_window_attributes(window, &keep)?.check()?;
    let send = |kind: u32, data: [u32; 5]| {
        let message = ClientMessageEvent::new(32, window, kind, data);
        x11.send_event(false, root, to_manager(), message).map(drop)
    };
    let state = atom(&x11, "_NET_WM_STATE")?;
    for name in [
        "_NET_WM_STATE_ABOVE",
        "_NET_WM_STATE_SKIP_TASKBAR",
        "_NET_WM_STATE_SKIP_PAGER",
        "_KDE_NET_WM_STATE_SKIP_SWITCHER",
        "_NET_WM_STATE_STICKY",
    ] {
        send(state, [ADD, atom(&x11, name)?, 0, PROGRAM, 0])?;
    }
    let desktop = atom(&x11, "_NET_WM_DESKTOP")?;
    send(desktop, [ALL_DESKTOPS, PROGRAM, 0, 0, 0])?;
    x11.flush()?;
    // The connection ends with this function, so the server must have read everything.
    x11.get_input_focus()?.reply()?;
    Ok(())
}

/// KWin ignores the desktop a window asks for, so it gets a script that sets it, runs once and is not installed.
fn show_on_all_desktops(file: &std::path::Path) -> Outcome<()> {
    const SERVICE: Option<&str> = Some("org.kde.KWin");
    const SCRIPTING: Option<&str> = Some("org.kde.kwin.Scripting");
    let bus = Bus::session()?;
    let script = format!(
        "for (const window of workspace.windowList()) if (window.pid === {}) window.onAllDesktops = true;",
        std::process::id()
    );
    file.parent().map_or(Ok(()), std::fs::create_dir_all)?;
    std::fs::write(file, script)?;
    let name = format!("riggy-view-{}", std::process::id());
    let path = file.to_string_lossy();
    let loaded = bus.call_method(
        SERVICE,
        "/Scripting",
        SCRIPTING,
        "loadScript",
        &(path.as_ref(), name.as_str()),
    )?;
    let number: i32 = loaded.body().deserialize()?;
    let ran = bus.call_method(
        SERVICE,
        format!("/Scripting/Script{number}"),
        Some("org.kde.kwin.Script"),
        "run",
        &(),
    );
    bus.call_method(SERVICE, "/Scripting", SCRIPTING, "unloadScript", &name)?;
    std::fs::remove_file(file)?;
    ran?;
    Ok(())
}

/// The screens, the main one first.
fn screens(x11: &RustConnection, screen: usize, bus: Option<&Bus>) -> Outcome<Vec<Screen>> {
    let root = x11.setup().roots[screen].root;
    let work_area = work_area(x11, root);
    let scale = scale(x11, root);
    let mut monitors = x11.randr_get_monitors(root, true)?.reply()?.monitors;
    monitors.sort_by_key(|monitor| !monitor.primary);
    monitors
        .into_iter()
        .map(|monitor| {
            let name = x11.get_atom_name(monitor.name)?.reply()?.name;
            let name = String::from_utf8_lossy(&name).into_owned();
            let area = Area {
                x: monitor.x.into(),
                y: monitor.y.into(),
                width: monitor.width.into(),
                height: monitor.height.into(),
            };
            let free = bus
                .and_then(|bus| plasma_area(bus, &name, scale))
                .and_then(|free| believable(free, area))
                .or_else(|| believable(work_area?, area))
                .unwrap_or(area);
            Ok(Screen { name, area, free })
        })
        .collect()
}

/// The part of a screen's area that is said to be free; none if that cannot be true, for example because another scale was meant.
fn believable(free: Area, screen: Area) -> Option<Area> {
    let free = free.shared_with(screen);
    (2 * free.width >= screen.width && 2 * free.height >= screen.height).then_some(free)
}

/// The area without panels on this screen, as Plasma knows it, in pixels.
fn plasma_area(bus: &Bus, screen: &str, scale: f64) -> Option<Area> {
    let answer = bus.call_method(
        Some("org.kde.plasmashell"),
        "/StrutManager",
        Some("org.kde.PlasmaShell.StrutManager"),
        "availableScreenRect",
        &screen,
    );
    let (x, y, width, height): (i32, i32, i32, i32) = answer.ok()?.body().deserialize().ok()?;
    let pixels = |length: i32| (f64::from(length) * scale).round() as i32;
    Some(Area {
        x: pixels(x),
        y: pixels(y),
        width: pixels(width),
        height: pixels(height),
    })
}

/// How many pixels X11 programs draw per unit of the desktop.
fn scale(x11: &RustConnection, root: u32) -> f64 {
    let resources = x11
        .get_property(
            false,
            root,
            AtomEnum::RESOURCE_MANAGER,
            AtomEnum::STRING,
            0,
            1 << 16,
        )
        .ok()
        .and_then(|answer| answer.reply().ok());
    resources
        .and_then(|found| {
            let text = String::from_utf8_lossy(&found.value).into_owned();
            let dpi = text
                .lines()
                .find_map(|line| line.strip_prefix("Xft.dpi:"))?;
            dpi.trim().parse::<f64>().ok()
        })
        .map_or(1.0, |dpi| dpi / 96.0)
}

/// The area without panels over all screens, after the standard.
fn work_area(x11: &RustConnection, root: u32) -> Option<Area> {
    let name = atom(x11, "_NET_WORKAREA").ok()?;
    let answer = x11.get_property(false, root, name, AtomEnum::CARDINAL, 0, 4);
    let answer = answer.ok()?.reply().ok()?;
    let numbers: Vec<i32> = answer.value32()?.map(|number| number as i32).collect();
    match numbers[..] {
        [x, y, width, height] => Some(Area {
            x,
            y,
            width,
            height,
        }),
        _ => None,
    }
}

fn is_locked(bus: &Bus) -> bool {
    let answer = bus.call_method(
        Some("org.freedesktop.ScreenSaver"),
        "/org/freedesktop/ScreenSaver",
        Some("org.freedesktop.ScreenSaver"),
        "GetActive",
        &(),
    );
    answer.is_ok_and(|answer| answer.body().deserialize().unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_believable_free_area_counts() {
        let screen = Area {
            x: 1920,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let above_panel = Area {
            height: 1020,
            ..screen
        };
        assert_eq!(believable(above_panel, screen), Some(above_panel));
        assert_eq!(believable(Area { x: 0, ..screen }, screen), None);
        assert_eq!(believable(Area::default(), screen), None);
    }
}
