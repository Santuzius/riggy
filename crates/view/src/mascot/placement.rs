//! Where the mascot's window goes. The window is always a square around Riggy.

use riggy_domain::screens::{Area, Screen};
use riggy_domain::settings::{MascotPlace, MascotSettings, Place};

/// How many pixels of the window stay on the screen when Riggy is outside. The space around it is wider.
const EDGE: i32 = 2;

/// The middle of the mascot: where the user has put it last on a screen that is there, else the bottom right corner of the main screen. None without a screen.
pub fn middle(mascot: &MascotSettings, screens: &[Screen]) -> Option<(i32, i32)> {
    kept_middle(&mascot.places, screens).or_else(|| {
        let free = screens.first()?.free;
        let half = mascot.size as i32 / 2;
        Some(free.closest((free.right() - half, free.bottom() - half)))
    })
}

fn kept_middle(places: &[Place], screens: &[Screen]) -> Option<(i32, i32)> {
    places.iter().find_map(|place| {
        let screen = screens.iter().find(|screen| screen.name == place.screen)?;
        let free = screen.free;
        // The screen may have become smaller since.
        Some(free.closest((
            free.right().saturating_sub(place.from_right),
            free.bottom().saturating_sub(place.from_bottom),
        )))
    })
}

/// Use the second mascot's own place if available, or find space beside the first.
pub fn beside(
    mascot: &MascotSettings,
    first: &MascotPlace,
    screens: &[Screen],
) -> Option<(i32, i32)> {
    if let Some(kept) = kept_middle(&mascot.places, screens) {
        return Some(kept);
    }
    let first = first.put_on(MascotSettings::default());
    let (x, y) = middle(&first, screens)?;
    let occupied = Area::around((x, y), first.size as i32);
    let size = mascot.size as i32;
    let gap = (first.size as i32 + size + 1) / 2;
    let candidates = [(x - gap, y), (x + gap, y), (x, y - gap), (x, y + gap)];
    let mut best = None;
    for candidate in candidates {
        for screen in screens {
            let free = screen.free;
            let margin_x = (size / 2).min(free.width / 2);
            let margin_y = (size / 2).min(free.height / 2);
            let point = (
                candidate
                    .0
                    .clamp(free.x + margin_x, free.right() - margin_x),
                candidate
                    .1
                    .clamp(free.y + margin_y, free.bottom() - margin_y),
            );
            let overlap = occupied.shared_with(Area::around(point, size));
            let distance = i64::from(point.0 - x).pow(2) + i64::from(point.1 - y).pow(2);
            let score = (
                i64::from(overlap.width) * i64::from(overlap.height),
                distance,
            );
            if best.is_none_or(|(current, _)| score < current) {
                best = Some((score, point));
            }
        }
    }
    best.map(|(_, point)| point)
}

/// The place of the point on the screen it is on, or the closest one.
fn place(point: (i32, i32), screens: &[Screen]) -> Option<Place> {
    let distance = |area: Area| {
        let (x, y) = area.closest(point);
        (x - point.0).pow(2) + (y - point.1).pow(2)
    };
    let screen = screens.iter().min_by_key(|screen| distance(screen.area))?;
    Some(Place {
        screen: screen.name.clone(),
        from_right: screen.free.right() - point.0,
        from_bottom: screen.free.bottom() - point.1,
    })
}

/// Keeps that the user has put the middle of the mascot there.
pub fn remember(mascot: &mut MascotSettings, middle: (i32, i32), screens: &[Screen]) {
    if let Some(place) = place(middle, screens) {
        mascot.places.retain(|kept| kept.screen != place.screen);
        mascot.places.insert(0, place);
    }
}

/// The place at the closest side of the desktop, left or right, where nothing is seen of a mascot of this size. Only the empty edge of its window is still on the screen: desktops hardly draw windows that are outside. None without a screen.
pub fn outside(middle: (i32, i32), size: i32, screens: &[Screen]) -> Option<(i32, i32)> {
    let beside = |area: Area| (area.y..area.y + area.height).contains(&middle.1);
    let level: Vec<Area> = screens.iter().map(|screen| screen.area).collect();
    let mut areas: Vec<Area> = level.iter().copied().filter(|&area| beside(area)).collect();
    if areas.is_empty() {
        areas = level;
    }
    let left = areas.iter().map(|area| area.x).min()?;
    let right = areas.iter().map(|area| area.right()).max()?;
    let half = size / 2 - EDGE;
    let x = if middle.0 - left < right - middle.0 {
        left - half
    } else {
        right + half
    };
    Some((x, middle.1))
}

/// The distance from which a camera with this opening angle, in degrees, sees everything up to `reach` around the point it looks at.
pub fn camera_distance(reach: f32, opening: f32) -> f32 {
    reach / (opening.to_radians() / 2.0).sin()
}

/// The opening angle, in degrees, with which a window of the width `window` shows everything as large as a window of the width `size` does with the angle `opening`.
pub fn widened(opening: f32, window: f32, size: f32) -> f32 {
    let half = (opening.to_radians() / 2.0).tan() * window / size;
    (2.0 * half.atan()).to_degrees()
}

/// The size after turning the mouse wheel by some notches; up makes it larger.
pub fn resized(size: u32, notches: f32, largest: u32) -> u32 {
    const NOTCH: f32 = 1.08;
    let (smallest, limit) = MascotSettings::SIZES;
    let size = size as f32 * NOTCH.powf(notches);
    (size.round() as u32).clamp(smallest, limit.min(largest).max(smallest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(name: &str, x: i32) -> Screen {
        let area = Area {
            x,
            y: 0,
            width: 1920,
            height: 1080,
        };
        let free = Area {
            height: 1020,
            ..area
        };
        Screen {
            name: name.into(),
            area,
            free,
        }
    }

    #[test]
    fn a_new_mascot_stands_on_the_panel_at_the_right() {
        let mascot = MascotSettings {
            size: 400,
            ..MascotSettings::default()
        };
        let screens = [screen("main", 0), screen("second", 1920)];
        assert_eq!(middle(&mascot, &screens), Some((1720, 820)));
        assert_eq!(middle(&mascot, &[]), None);
    }

    #[test]
    fn each_screen_keeps_its_own_place() {
        let mut mascot = MascotSettings::default();
        let (main, second) = (screen("main", 0), screen("second", 1920));
        let both = [main.clone(), second];
        remember(&mut mascot, (300, 500), &both);
        remember(&mut mascot, (2500, 600), &both);
        remember(&mut mascot, (2600, 700), &both);
        assert_eq!(mascot.places.len(), 2);
        assert_eq!(middle(&mascot, &both), Some((2600, 700)));
        assert_eq!(middle(&mascot, &[main]), Some((300, 500)));
    }

    #[test]
    fn the_second_mascot_uses_its_own_place_or_stands_beside_the_first() {
        let screens = [screen("main", 0), screen("second", 1920)];
        let mut mascot = MascotSettings::default();
        let mut first = MascotPlace::default();
        assert_eq!(beside(&mascot, &first, &screens), Some((1290, 810)));
        first.places = vec![place((2750, 500), &screens).unwrap()];
        assert_eq!(beside(&mascot, &first, &screens), Some((2330, 500)));
        remember(&mut mascot, (900, 600), &screens);
        assert_eq!(beside(&mascot, &first, &screens), Some((900, 600)));
        assert_eq!(beside(&mascot, &first, &screens[1..]), Some((2330, 500)));
    }

    #[test]
    fn a_smaller_screen_still_shows_the_mascot() {
        let mut mascot = MascotSettings::default();
        remember(&mut mascot, (10, 10), &[screen("main", 0)]);
        let mut small = screen("main", 0);
        small.free.width = 1280;
        small.free.height = 660;
        assert_eq!(middle(&mascot, &[small]), Some((0, 0)));
    }

    #[test]
    fn riggy_leaves_through_the_closest_side_of_the_whole_desktop() {
        let both = [screen("main", 0), screen("second", 1920)];
        assert_eq!(outside((1700, 800), 400, &both), Some((-198, 800)));
        assert_eq!(outside((2200, 800), 400, &both), Some((4038, 800)));
        assert_eq!(outside((1700, 800), 400, &both[..1]), Some((2118, 800)));
        assert_eq!(outside((1700, 800), 400, &[]), None);
    }

    #[test]
    fn a_larger_window_shows_more_around_the_same_picture() {
        assert!((widened(24.0, 420.0, 420.0) - 24.0).abs() < 1e-4);
        let twice = widened(24.0, 840.0, 420.0).to_radians() / 2.0;
        let once = 24f32.to_radians() / 2.0;
        assert!((twice.tan() - 2.0 * once.tan()).abs() < 1e-5);
    }

    #[test]
    fn the_wheel_stays_within_the_limits() {
        assert!(resized(400, 1.0, 1080) > 400);
        assert_eq!(resized(400, -100.0, 1080), MascotSettings::SIZES.0);
        assert_eq!(resized(400, 100.0, 1080), 1080);
        // There and back again leaves no visible difference.
        assert!(resized(resized(400, 3.0, 1080), -3.0, 1080).abs_diff(400) <= 1);
    }
}
