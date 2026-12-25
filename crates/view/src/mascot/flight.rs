//! Riggy's way over the screens: after the hand that holds it, to a place, or away.

use godot::prelude::*;

use crate::motion::Glide;

/// A flight has ended this many pixels from its goal, once it is slower than this many pixels per second.
const ARRIVED: f32 = 0.5;
const SLOW: f32 = 8.0;
/// How fast it reaches the speed with which it flies away.
const ACCELERATION: f32 = 3.0;

/// How it crosses the screens. Speeds point to the right, in pixels per second.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Manner {
    /// Glides to its goal.
    Gliding,
    /// Flies to its goal at this speed until it has to brake.
    Arriving(f32),
    /// Flies away until it has this speed, and has no goal any more.
    Leaving(f32),
}

/// The way of Riggy's middle over the screens, in pixels.
#[derive(Clone, Copy, Debug)]
pub struct Flight {
    across: Glide,
    down: Glide,
    goal: Vector2,
    /// Where Riggy's middle lies, seen from the mouse that holds it. None once the user has let go.
    grip: Option<Vector2>,
    manner: Manner,
}

impl Flight {
    /// Riggy still rests with its middle there.
    pub fn from(middle: Vector2) -> Self {
        Self {
            across: Glide::at(middle.x),
            down: Glide::at(middle.y),
            goal: middle,
            grip: None,
            manner: Manner::Gliding,
        }
    }

    /// Riggy comes from there at this speed, in pixels per second.
    pub fn arriving(from: Vector2, goal: Vector2, speed: f32) -> Self {
        let speed = speed * (goal.x - from.x).signum();
        Self {
            across: Glide::passing(from.x, speed),
            goal,
            manner: Manner::Arriving(speed),
            ..Self::from(from)
        }
    }

    /// Whether it still flies to its goal at full speed, and does so to the right.
    pub fn arrives_to_the_right(&self) -> Option<bool> {
        match self.manner {
            Manner::Arriving(speed) => Some(speed > 0.0),
            _ => None,
        }
    }

    /// Flies there by itself, also in the middle of a flight.
    pub fn head_for(&mut self, goal: Vector2) {
        self.grip = None;
        self.manner = Manner::Gliding;
        self.goal = goal;
    }

    /// Flies away to the side, ever faster until it has this speed to the right, in pixels per second.
    pub fn leave(&mut self, speed: f32) {
        self.grip = None;
        self.manner = Manner::Leaving(speed);
    }

    pub fn goal(&self) -> Vector2 {
        self.goal
    }

    /// The user does not hold Riggy any more; it flies on.
    pub fn release(&mut self) {
        self.grip = None;
    }

    /// The user takes hold of Riggy at this point, seen from its middle; also in the middle of a flight.
    pub fn hold(&mut self, point: Vector2) {
        self.manner = Manner::Gliding;
        self.grip = Some(-point);
    }

    /// Follows the mouse for `delta` seconds. After the user has let go, Riggy flies on to where the mouse was then.
    pub fn follow(&mut self, mouse: Vector2, pressed: bool, rate: f32, delta: f32) {
        match self.manner {
            Manner::Leaving(speed) => {
                self.across = self.across.at_speed(speed, ACCELERATION, delta);
                self.down = self.down.at_speed(0.0, ACCELERATION, delta);
                return;
            }
            // From this far away, gliding begins with the same speed and only brakes.
            Manner::Arriving(speed) if (self.goal.x - self.across.place) / speed > 1.0 / rate => {
                self.across = self.across.at_speed(speed, ACCELERATION, delta);
                self.down = self.down.towards(self.goal.y, rate, delta);
                return;
            }
            Manner::Arriving(_) => self.manner = Manner::Gliding,
            Manner::Gliding => {}
        }
        if let Some(grip) = self.grip {
            self.goal = mouse + grip;
        }
        if !pressed {
            self.grip = None;
        }
        self.across = self.across.towards(self.goal.x, rate, delta);
        self.down = self.down.towards(self.goal.y, rate, delta);
        if self.has_arrived() {
            (self.across, self.down) = (Glide::at(self.goal.x), Glide::at(self.goal.y));
        }
    }

    pub fn middle(&self) -> Vector2 {
        Vector2::new(self.across.place, self.down.place)
    }

    /// Pixels per second to the right and down.
    pub fn speed(&self) -> Vector2 {
        Vector2::new(self.across.speed(), self.down.speed())
    }

    /// Nobody holds Riggy any more, and it is where it should be.
    pub fn has_arrived(&self) -> bool {
        let way = self.goal - self.middle();
        self.grip.is_none()
            && self.manner == Manner::Gliding
            && way.length() < ARRIVED
            && self.speed().length() < SLOW
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: f32 = 1.0 / 60.0;

    #[test]
    fn riggy_lands_where_the_user_lets_go() {
        let mut flight = Flight::from(Vector2::new(500.0, 400.0));
        flight.hold(Vector2::new(20.0, -10.0));
        flight.follow(Vector2::new(920.0, 190.0), true, 5.0, PICTURE);
        assert!(flight.middle().x < 510.0, "it starts gently");
        flight.follow(Vector2::new(920.0, 190.0), false, 5.0, PICTURE);
        let mut pictures = 0;
        while !flight.has_arrived() {
            // The mouse goes on without Riggy.
            flight.follow(Vector2::ZERO, false, 5.0, PICTURE);
            pictures += 1;
        }
        assert_eq!(flight.middle(), Vector2::new(900.0, 200.0));
        assert!((60..180).contains(&pictures));
    }

    #[test]
    fn riggy_flies_away_ever_faster_and_comes_back_when_wanted() {
        let mut flight = Flight::from(Vector2::new(500.0, 400.0));
        flight.leave(-2000.0);
        for _ in 0..30 {
            let before = flight.speed().x;
            flight.follow(Vector2::ZERO, false, 5.0, PICTURE);
            assert!(flight.speed().x < before && !flight.has_arrived());
        }
        assert!(flight.middle().x < 200.0);
        assert_eq!(flight.middle().y, 400.0);
        flight.head_for(Vector2::new(500.0, 400.0));
        for _ in 0..180 {
            flight.follow(Vector2::ZERO, false, 5.0, PICTURE);
        }
        assert!(flight.has_arrived());
    }

    #[test]
    fn riggy_arrives_at_full_speed_and_only_brakes() {
        let mut flight = Flight::arriving(
            Vector2::new(-200.0, 400.0),
            Vector2::new(900.0, 400.0),
            2000.0,
        );
        assert_eq!(flight.arrives_to_the_right(), Some(true));
        let mut pictures = 0;
        while !flight.has_arrived() {
            let before = flight.speed().x;
            flight.follow(Vector2::ZERO, false, 5.0, PICTURE);
            assert!(flight.speed().x <= before + 0.1);
            assert!(
                flight.middle().x < 901.0,
                "it does not swing past its place"
            );
            pictures += 1;
        }
        assert_eq!(flight.arrives_to_the_right(), None);
        assert!((60..180).contains(&pictures));
    }

    #[test]
    fn a_click_moves_nothing_and_a_held_riggy_has_not_arrived() {
        let mouse = Vector2::new(3.0, 4.0);
        let mut flight = Flight::from(Vector2::ZERO);
        flight.hold(mouse);
        flight.follow(mouse, true, 5.0, PICTURE);
        assert!(!flight.has_arrived());
        flight.follow(mouse, false, 5.0, PICTURE);
        assert!(flight.has_arrived());
        assert_eq!(flight.middle(), Vector2::ZERO);
    }
}
