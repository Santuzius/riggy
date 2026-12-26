//! The screens, their free areas and whether they are locked.

use riggy_domain::screens::{Area, Screen};
use x11rb::connection::Connection as _;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{AtomEnum, ConnectionExt as _};
use x11rb::rust_connection::RustConnection;
use zbus::blocking::Connection as Bus;

use super::{Outcome, atom};

/// The screens, the main one first.
pub(super) fn screens(
    x11: &RustConnection,
    screen: usize,
    bus: Option<&Bus>,
) -> Outcome<Vec<Screen>> {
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
pub(super) fn scale(x11: &RustConnection, root: u32) -> f64 {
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

pub(super) fn is_locked(bus: &Bus) -> bool {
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
