//! Where the mascot's window goes. The window is always a square around Riggy.

use riggy_domain::screens::{Area, Screen};
use riggy_domain::settings::{MascotSettings, Place};

/// The middle of the mascot: where the user has put it last on a screen that is there, else the bottom right corner of the main screen. None without a screen.
pub fn middle(mascot: &MascotSettings, screens: &[Screen]) -> Option<(i32, i32)> {
    let kept = mascot.places.iter().find_map(|place| {
        let screen = screens.iter().find(|screen| screen.name == place.screen)?;
        Some((screen, place.from_right, place.from_bottom))
    });
    let half = mascot.size as i32 / 2;
    let (screen, from_right, from_bottom) =
        kept.or_else(|| screens.first().map(|screen| (screen, half, half)))?;
    let free = screen.free;
    // The screen may have become smaller since.
    Some(free.closest((free.right() - from_right, free.bottom() - from_bottom)))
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
    fn a_smaller_screen_still_shows_the_mascot() {
        let mut mascot = MascotSettings::default();
        remember(&mut mascot, (10, 10), &[screen("main", 0)]);
        let mut small = screen("main", 0);
        small.free.width = 1280;
        small.free.height = 660;
        assert_eq!(middle(&mascot, &[small]), Some((0, 0)));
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
