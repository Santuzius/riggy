//! How Riggy's camera focuses. A ring turns, slanted slots in its sleeve push the barrel in and out, and rails keep the barrel from turning. The focus goes from 0, all the way in, to 1, all the way out; both parts follow it.

use std::f32::consts::FRAC_PI_2;

use godot::prelude::{Vector2, Vector3};

/// How far the ring turns on the whole way; `rays.gdshader` knows the same number.
pub const TURN: f32 = FRAC_PI_2;
/// Where the front of the barrel is, in the size of Riggy, when it is all the way in or out. The slots in `riggy.blend` are cut for it.
const FRONT: (f32, f32) = (0.36, 0.52);

/// How far away is what Riggy looks at, in metres: its own pictures on the glass, the user in front of the screen, and distant objects.
pub const PICTURE: f32 = 0.13;
pub const USER: f32 = 0.7;
pub const FAR: f32 = 5.0;

/// How fast the camera follows, and how much of its swing is lost: with less than 1 it goes a little too far and comes back, like a camera that searches for the sharpest picture.
const RATE: f32 = 6.5;
const DAMPING: f32 = 0.68;
/// How much of its speed is left when it is thrown back at the end of its way.
const THROWN_BACK: f32 = 0.35;
/// The longest time that is calculated at once, in seconds.
const STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    /// From 0 to 1.
    pub place: f32,
    speed: f32,
}

impl Default for Focus {
    /// Looks at the user.
    fn default() -> Self {
        Self {
            place: Self::on(USER),
            speed: 0.0,
        }
    }
}

impl Focus {
    /// The focus for something this many metres away. Twice as far is always the same way for the camera.
    pub fn on(metres: f32) -> f32 {
        ((metres / PICTURE).ln() / (FAR / PICTURE).ln()).clamp(0.0, 1.0)
    }

    /// The focus `delta` seconds later while the camera looks at something this many metres away.
    pub fn towards(self, metres: f32, delta: f32) -> Self {
        let goal = Self::on(metres);
        let Self {
            mut place,
            mut speed,
        } = self;
        let steps = (delta / STEP).ceil().max(1.0);
        let step = delta / steps;
        for _ in 0..steps as u32 {
            speed += (RATE * RATE * (goal - place) - 2.0 * DAMPING * RATE * speed) * step;
            place += speed * step;
            if !(0.0..=1.0).contains(&place) {
                place = place.clamp(0.0, 1.0);
                speed *= -THROWN_BACK;
            }
        }
        // Comes to rest at some time, so that nothing has to be set any more.
        if (place - goal).abs() < 1e-4 && speed.abs() < 1e-3 {
            (place, speed) = (goal, 0.0);
        }
        Self { place, speed }
    }

    /// How far the ring is turned against the clock, as the user sees it, in radians.
    pub fn turn(self) -> f32 {
        TURN * (self.place - 0.5)
    }

    /// Where the front of the barrel is.
    pub fn front(self) -> f32 {
        FRONT.0 + (FRONT.1 - FRONT.0) * self.place
    }
}

/// The eye for which the pictures are drawn on the glass, while Riggy looks straight ahead: that of the user, but only a little beside the middle, since the pictures would leave the glass otherwise. The user in front of Riggy sees them without any distortion.
pub fn eye_in_front(eye: Vector3) -> Vector3 {
    /// In radians.
    const BESIDE: f32 = 0.21;
    /// The closest distance, in the size of Riggy.
    const CLOSEST: f32 = 2.0;
    let distance = eye.length().max(CLOSEST);
    let aside = Vector2::new(eye.x, eye.y);
    let angle = aside.length().atan2(eye.z).min(BESIDE);
    let aside = aside.try_normalized().unwrap_or(Vector2::ZERO) * angle.sin();
    Vector3::new(aside.x, aside.y, angle.cos()) * distance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_in_for_its_pictures_and_out_for_distant_objects() {
        assert!(Focus::on(PICTURE).abs() < 1e-6 && (Focus::on(FAR) - 1.0).abs() < 1e-6);
        assert!((0.4..0.5).contains(&Focus::on(USER)));
        assert_eq!((Focus::on(0.01), Focus::on(100.0)), (0.0, 1.0));
    }

    #[test]
    fn it_goes_a_little_too_far_stays_on_its_way_and_comes_to_rest() {
        for (from, to) in [(PICTURE, USER), (USER, 2.0), (2.0, USER)] {
            let mut focus = Focus {
                place: Focus::on(from),
                speed: 0.0,
            };
            let way = Focus::on(to) - focus.place;
            let mut furthest = 0.0_f32;
            for _ in 0..90 {
                focus = focus.towards(to, 1.0 / 30.0);
                furthest = furthest.max((focus.place - Focus::on(from)) / way);
            }
            assert!((1.01..1.12).contains(&furthest), "{furthest}");
            assert_eq!(focus.place, Focus::on(to));
        }
        let mut focus = Focus::default();
        for metres in [PICTURE, FAR, PICTURE] {
            for _ in 0..90 {
                focus = focus.towards(metres, 1.0 / 30.0);
                assert!((0.0..=1.0).contains(&focus.place));
            }
            assert_eq!(focus.place, Focus::on(metres));
        }
    }

    #[test]
    fn the_frame_rate_makes_no_difference() {
        let after_half_a_second = |frames: u8| {
            let delta = 0.5 / f32::from(frames);
            (0..frames).fold(Focus::default(), |focus, _| focus.towards(FAR, delta))
        };
        let (slow, fast) = (after_half_a_second(5), after_half_a_second(60));
        assert!((slow.place - fast.place).abs() < 1e-3);
    }

    #[test]
    fn the_eye_stays_in_front() {
        let near = |a: Vector3, b: Vector3| a.distance_to(b) < 1e-4;
        let straight = Vector3::new(0.0, 0.0, 6.0);
        assert!(near(eye_in_front(straight), straight));
        let above = Vector3::new(0.0, 1.0, 5.9);
        assert!(near(eye_in_front(above), above));
        for beside in [Vector3::new(5.0, 0.0, 1.0), Vector3::new(0.1, 0.0, -6.0)] {
            let eye = eye_in_front(beside);
            assert!(eye.z > 0.97 * eye.length() && eye.x > 0.0);
        }
    }
}
