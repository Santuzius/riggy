//! Where the mascot's window goes. The window is always a square around Riggy.

use riggy_domain::screens::{Area, Screen};
use riggy_domain::settings::{MascotPlace, Place};

/// How many pixels of the window stay on the screen when Riggy is outside. The space around it is wider.
const EDGE: i32 = 2;

/// Where the first mascots stand, as a loose group in the bottom right corner: their middles from there, in their own size. Between those above and those below is space for a text bubble.
const GROUP: [(f32, f32); 4] = [(0.5, 0.5), (1.62, 0.64), (0.68, 1.86), (1.78, 2.0)];

/// The middle of the mascot: where the user has put it last on a screen that is there, else the bottom right corner of the main screen. None without a screen.
pub fn middle(mascot: &MascotPlace, screens: &[Screen]) -> Option<(i32, i32)> {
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

/// The mascot's own place if it has one, else free space beside the mascots that came before it, best in a row with them on the same screen: above each is its text bubble.
pub fn beside(
    mascot: &MascotPlace,
    others: &[MascotPlace],
    screens: &[Screen],
) -> Option<(i32, i32)> {
    if others.is_empty() || kept_middle(&mascot.places, screens).is_some() {
        return middle(mascot, screens);
    }
    let is_kept = |other: &MascotPlace| kept_middle(&other.places, screens).is_some();
    if !others.iter().any(is_kept)
        && let Some(middle) = in_group(mascot, others, screens)
    {
        return Some(middle);
    }
    let size = mascot.size as i32;
    let mut occupied = Vec::new();
    let mut candidates = Vec::new();
    for (number, other) in others.iter().enumerate() {
        let (x, y) = beside(other, &others[..number], screens)?;
        occupied.push(Area::around((x, y), other.size as i32));
        let gap = (other.size as i32 + size + 1) / 2;
        candidates.extend([(false, (x - gap, y)), (false, (x + gap, y))]);
        candidates.extend([(true, (x, y - gap)), (true, (x, y + gap))]);
    }
    let (x, y) = beside(&others[0], &[], screens)?;
    let mut best = None;
    for (is_column, candidate) in candidates {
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
            let overlaps = occupied.iter().map(|other| {
                let overlap = other.shared_with(Area::around(point, size));
                i64::from(overlap.width) * i64::from(overlap.height)
            });
            let distance = i64::from(point.0 - x).pow(2) + i64::from(point.1 - y).pow(2);
            let is_elsewhere = screen.area.closest((x, y)) != (x, y);
            let score = (overlaps.sum::<i64>(), is_elsewhere, is_column, distance);
            if best.is_none_or(|(current, _)| score < current) {
                best = Some((score, point));
            }
        }
    }
    best.map(|(_, point)| point)
}

/// The place in the [`GROUP`] after these others; none if they are not all of the same size or the main screen is too small for it.
fn in_group(
    mascot: &MascotPlace,
    others: &[MascotPlace],
    screens: &[Screen],
) -> Option<(i32, i32)> {
    let free = screens.first()?.free;
    let size = mascot.size as f32;
    let fits = GROUP.iter().all(|(right, bottom)| {
        (right + 0.5) * size <= free.width as f32 && (bottom + 0.5) * size <= free.height as f32
    });
    let are_alike = others.iter().all(|other| other.size == mascot.size);
    let (right, bottom) = GROUP.get(others.len()).filter(|_| fits && are_alike)?;
    Some((
        free.right() - (right * size) as i32,
        free.bottom() - (bottom * size) as i32,
    ))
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
pub fn remember(mascot: &mut MascotPlace, middle: (i32, i32), screens: &[Screen]) {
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
    let (smallest, limit) = MascotPlace::SIZES;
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
        let mascot = MascotPlace {
            size: 400,
            ..MascotPlace::default()
        };
        let screens = [screen("main", 0), screen("second", 1920)];
        assert_eq!(middle(&mascot, &screens), Some((1720, 820)));
        assert_eq!(middle(&mascot, &[]), None);
    }

    #[test]
    fn each_screen_keeps_its_own_place() {
        let mut mascot = MascotPlace::default();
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
    fn mascots_use_their_own_places_or_stand_beside_the_others() {
        let screens = [screen("main", 0), screen("second", 1920)];
        let mut mascot = MascotPlace::default();
        let mut others = [MascotPlace::default(), MascotPlace::default()];
        assert_eq!(beside(&mascot, &others[..1], &screens), Some((1290, 810)));
        assert_eq!(beside(&mascot, &others, &screens), Some((870, 810)));
        others[0].places = vec![place((2750, 500), &screens).unwrap()];
        assert_eq!(beside(&mascot, &others[..1], &screens), Some((2330, 500)));
        assert_eq!(beside(&mascot, &others, &screens), Some((3170, 500)));
        let first = &others[..1];
        remember(&mut mascot, (900, 600), &screens);
        assert_eq!(beside(&mascot, first, &screens), Some((900, 600)));
        assert_eq!(beside(&mascot, first, &screens[1..]), Some((2330, 500)));
    }

    #[test]
    fn new_mascots_stand_in_a_loose_group_that_leaves_most_of_the_screen_free() {
        let mascot = MascotPlace {
            size: MascotPlace::FIRST_SIZE,
            ..MascotPlace::default()
        };
        let others = [mascot.clone(), mascot.clone(), mascot.clone()];
        let screens = [screen("main", 0)];
        let size = mascot.size as i32;
        let mut placed: Vec<Area> = Vec::new();
        for number in 0..=others.len() {
            let middle = beside(&mascot, &others[..number], &screens).unwrap();
            let area = Area::around(middle, size);
            assert_eq!(area.shared_with(screens[0].free), area);
            for other in &placed {
                let overlap = other.shared_with(area);
                assert_eq!(overlap.width * overlap.height, 0);
            }
            placed.push(area);
        }
        assert!(placed.iter().all(|area| area.x > 1920 / 2));
    }

    #[test]
    fn four_default_mascots_fit_on_one_screen() {
        let mascot = MascotPlace::default();
        let others = [
            MascotPlace::default(),
            MascotPlace::default(),
            MascotPlace::default(),
        ];
        let full = screen("main", 0);
        let compact = Screen {
            area: Area {
                width: 1440,
                height: 900,
                ..full.area
            },
            free: Area {
                width: 1440,
                height: 900,
                ..full.free
            },
            ..full.clone()
        };
        for screen in [full, compact] {
            let free = screen.free;
            let screens = [screen];
            let mut placed: Vec<Area> = Vec::new();
            for number in 0..=others.len() {
                let centre = beside(&mascot, &others[..number], &screens).unwrap();
                let area = Area::around(centre, mascot.size as i32);
                assert_eq!(area.shared_with(free), area);
                for other in &placed {
                    let overlap = other.shared_with(area);
                    assert_eq!(overlap.width * overlap.height, 0);
                }
                placed.push(area);
            }
        }
    }

    #[test]
    fn a_smaller_screen_still_shows_the_mascot() {
        let mut mascot = MascotPlace::default();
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
        assert_eq!(resized(400, -100.0, 1080), MascotPlace::SIZES.0);
        assert_eq!(resized(400, 100.0, 1080), 1080);
        // There and back again leaves no visible difference.
        assert!(resized(resized(400, 3.0, 1080), -3.0, 1080).abs_diff(400) <= 1);
    }
}
