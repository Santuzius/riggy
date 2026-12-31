//! Movements that are calculated because they depend on what happens; everything else is an animation in the Godot files.

use godot::prelude::*;
use riggy_domain::settings::MascotSettings;

/// How far a pixel of the mouse turns Riggy, in degrees.
const TURN: f32 = 0.5;

/// How the user has turned Riggy away from its usual direction, in degrees: to the side, and up or down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    pub side: f32,
    pub tilt: f32,
}

impl Turn {
    /// As the user has turned Riggy on the desktop.
    pub fn of(mascot: &MascotSettings) -> Self {
        Self {
            side: mascot.turn,
            tilt: mascot.tilt,
        }
    }

    /// The mouse has gone this far.
    pub fn by(self, pixels: Vector2) -> Self {
        const LIMIT: f32 = MascotSettings::TILT_LIMIT;
        Self {
            side: (self.side + pixels.x * TURN + 180.0).rem_euclid(360.0) - 180.0,
            tilt: (self.tilt + pixels.y * TURN).clamp(-LIMIT, LIMIT),
        }
    }

    /// Up and down is always meant as the user sees it, however far Riggy is turned.
    pub fn basis(self) -> Basis {
        let tilt = Basis::from_axis_angle(Vector3::RIGHT, self.tilt.to_radians());
        tilt * Basis::from_axis_angle(Vector3::UP, self.side.to_radians())
    }
}

/// The way from `value` to `goal` after `delta` seconds, fast at first and then ever slower. About two thirds of it take `1 / rate` seconds, however many pictures are drawn meanwhile.
pub fn eased(value: f32, goal: f32, rate: f32, delta: f32) -> f32 {
    goal + (value - goal) * (-rate * delta).exp()
}

/// The movement of something heavy: it starts and stops gently and never swings past its goal.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glide {
    pub place: f32,
    speed: f32,
}

impl Glide {
    /// Rests there.
    pub fn at(place: f32) -> Self {
        Self { place, speed: 0.0 }
    }

    /// Passes this place at this speed.
    pub fn passing(place: f32, speed: f32) -> Self {
        Self { place, speed }
    }

    /// How far it comes per second at this moment.
    pub fn speed(self) -> f32 {
        self.speed
    }

    /// The movement `delta` seconds later if it only has to reach a speed, not a place.
    pub fn at_speed(self, goal: f32, rate: f32, delta: f32) -> Self {
        let speed = eased(self.speed, goal, rate, delta);
        Self {
            place: self.place + goal * delta + (self.speed - speed) / rate,
            speed,
        }
    }

    /// The movement `delta` seconds later. Most of the way takes `4 / rate` seconds.
    pub fn towards(self, goal: f32, rate: f32, delta: f32) -> Self {
        // A spring with critical damping, solved exactly.
        let way = self.place - goal;
        let push = (self.speed + rate * way) * delta;
        let left = (-rate * delta).exp();
        Self {
            place: goal + (way + push) * left,
            speed: (self.speed - rate * push) * left,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movements_do_not_depend_on_the_frame_rate() {
        let after_a_second = |frames: u8| {
            let delta = 1.0 / f32::from(frames);
            (0..frames).fold((0.0, Glide::default()), |(value, glide), _| {
                (
                    eased(value, 1.0, 3.0, delta),
                    glide.towards(1.0, 3.0, delta),
                )
            })
        };
        let (slow, fast) = (after_a_second(10), after_a_second(60));
        assert!((slow.0 - fast.0).abs() < 1e-3);
        assert!((slow.1.place - fast.1.place).abs() < 1e-3);
    }

    #[test]
    fn a_glide_reaches_its_speed_whatever_the_frame_rate() {
        let after_a_second = |frames: u8| {
            let delta = 1.0 / f32::from(frames);
            (0..frames).fold(Glide::at(5.0), |glide, _| glide.at_speed(9.0, 3.0, delta))
        };
        let (slow, fast) = (after_a_second(10), after_a_second(60));
        assert!((slow.place - fast.place).abs() < 1e-3);
        assert!(fast.speed() > 8.0 && fast.speed() < 9.0);
        assert!(fast.place > 5.0 && fast.place < 14.0);
    }

    #[test]
    fn a_glide_starts_gently_and_does_not_swing_past_its_goal() {
        let mut glide = Glide::default();
        let first = glide.towards(1.0, 3.0, 0.02).place;
        let mut fastest = 0.0_f32;
        for _ in 0..200 {
            let next = glide.towards(1.0, 3.0, 0.02);
            fastest = fastest.max(next.place - glide.place);
            assert!(next.place >= glide.place && next.place <= 1.0);
            glide = next;
        }
        assert!(first < fastest / 5.0);
        assert!((glide.place - 1.0).abs() < 0.01);
    }
}
