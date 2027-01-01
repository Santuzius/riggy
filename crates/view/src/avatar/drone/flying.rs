//! How the drone turns, leans and moves its wings.

use std::f32::consts::FRAC_PI_2;

use godot::prelude::*;
use riggy_domain::agent::AgentState;

use super::{Drone, GLANCES, ON_COURSE};
use crate::avatar::camera;
use crate::avatar::{Act, Noticed, Travel};
use crate::hologram::Shown;
use crate::motion::eased;

/// How far it glances to the side and up or down, in radians, while it is idle and while it works.
const GLANCE: Vector2 = Vector2::new(0.45, 0.16);
const WORKING_GLANCE: Vector2 = Vector2::new(0.2, 0.08);
/// How far it turns after what happens at the edge of its game, and how often it looks at the user instead, from 0 to 1.
const WATCHING: Vector2 = Vector2::new(0.2, 0.14);
const LOOKS_UP: f32 = 0.25;
/// How far in front of it is what catches its eye, in its own sizes: the closer, the further it turns to look there.
pub(super) const NOTICED: f32 = 0.35;
/// How far it turns at most for that from where the user has turned it, to each side and up or down, in radians.
pub(super) const NOTICING_LIMIT: Vector2 = Vector2::new(2.0, 1.5);
/// How far the camera looks then, in metres, for something right in front of it and for each of its own sizes beside.
const NOTICED_SIGHT: (f32, f32) = (0.2, 0.2);
/// How far away is what it looks at while it is idle, in metres, at least and at most.
const IDLE_SIGHTS: (f32, f32) = (0.5, camera::FAR);
/// How fast it turns by itself, and when the user wants it to look straight ahead.
const TURN_RATE: f32 = 3.5;
const STILL_RATE: f32 = 7.0;
/// The same while it follows what catches its eye, and which part of the way it turns there: its eye does the rest.
const NOTICING_RATE: f32 = 3.3;
const FOLLOWING: f32 = 0.7;
/// How far it looks up or down, turns and leans to where it flies, in radians, when it is very fast.
const FLIGHT: Vector3 = Vector3::new(0.35, 0.7, 0.4);
/// The speed at which it does half of that and spreads its wings, in its own sizes per second.
const FLIGHT_SPEED: f32 = 2.0;
/// How far it lowers its nose, in radians, when it flies forward very fast.
const DIVE: f32 = 0.45;
/// How fast it turns to where it flies, and the part of the turn after which it sets off.
const COURSE_RATE: f32 = 7.0;
/// How far the wings spread, in radians, and the speed in radians per second at which they do.
const WINGS: f32 = 0.3;
const WINGS_SPEED: f32 = 0.9;
const WINGS_RISE: f32 = 8.0;
const WINGS_FALL: f32 = 3.0;

impl Drone {
    /// Whether it flies, or turns to where it will. Before it leaves, its hologram becomes the ring.
    fn flies(&self) -> bool {
        let is_flying = matches!(self.travel, Travel::Flying { .. });
        // One that has just flown in does not turn back.
        let is_turned = self.course.place > ON_COURSE;
        is_flying && (!self.leaves() || is_turned || self.hologram.is_ring())
    }

    /// Turns to where it looks. The user has turned it so that it sees them when it looks straight ahead.
    pub(super) fn turn(&mut self, delta: f32) {
        let is_held = self.is_held();
        let reach = match self.act() {
            _ if is_held => Vector2::ZERO,
            Act::Shows(AgentState::Question | AgentState::Plan) => Vector2::ZERO,
            Act::Shows(AgentState::Working | AgentState::Waiting) => WORKING_GLANCE,
            Act::Shows(AgentState::Done) | Act::Idle => GLANCE,
            Act::Plays => WATCHING,
        };
        self.next_glance -= delta;
        if self.next_glance < 0.0 {
            let mut random = || self.rng.f32();
            self.next_glance = GLANCES.0 + (GLANCES.1 - GLANCES.0) * random();
            self.glance = Vector2::new(2.0 * random() - 1.0, 2.0 * random() - 1.0);
            let (closest, furthest) = IDLE_SIGHTS;
            self.idle_sight = closest * (furthest / closest).powf(random());
        }
        let (looks_at, sight) = match self.hologram.focus() {
            // The game is in front of it, with its left on the right of the user.
            Some(focus) if self.glance.x < 1.0 - 2.0 * LOOKS_UP => {
                (Vector2::new(focus.x, -focus.y), camera::PICTURE)
            }
            Some(_) => (Vector2::ZERO, camera::USER),
            None if self.hologram.shown() != Shown::Ring => (self.glance, camera::PICTURE),
            // The less it is to move, the closer it stays to the user with its eye, too.
            None => {
                let away =
                    (self.idle_sight / camera::USER).powf(self.look.common.movement.min(1.0));
                (self.glance, camera::USER * away)
            }
        };
        let flies = self.flies();
        self.sight = if flies {
            camera::FAR
        } else if is_held && sight != camera::PICTURE {
            camera::USER
        } else {
            sight
        };
        let turned = self.base().get_global_basis().orthonormalized();
        let mut goal = looks_at * reach * self.look.common.movement;
        let mut rate = if self.still { STILL_RATE } else { TURN_RATE };
        if let Some(Noticed { place, speed }) = self.follows() {
            let (closest, further) = NOTICED_SIGHT;
            self.sight = closest + further * place.length();
            goal = turned_to(place, turned) * FOLLOWING;
            rate = NOTICING_RATE * speed;
        }
        self.to_the_left = self.to_the_left.towards(goal.x, rate, delta);
        self.down = self.down.towards(goal.y, rate, delta);
        let rotation = Vector3::new(self.down.place, self.to_the_left.place, 0.0);
        let looks = Basis::from_euler(EulerOrder::YXZ, rotation);
        // The user sees it lean to where it hovers, wherever it looks.
        let speed = self.travel.speed();
        let hovers = leaning(speed) * turned * looks;
        if let Travel::Flying { to_the_right, .. } = self.travel {
            self.to_the_right = to_the_right;
        }
        let goal = f32::from(u8::from(flies));
        self.course = self.course.towards(goal, COURSE_RATE, delta);
        let heads = heading(speed, self.to_the_right).get_quaternion();
        let attitude = hovers.get_quaternion().slerp(heads, self.course.place);
        self.body
            .set_basis(turned.transposed() * Basis::from_quaternion(attitude));
    }

    /// Spreads the wings while it flies or turns, whoever turns it, and the outer one further.
    pub(super) fn spread_wings(&mut self, delta: f32) {
        let attitude = self.body.get_global_basis().orthonormalized();
        let attitude = attitude.get_quaternion();
        let before = self.attitude.replace(attitude).unwrap_or(attitude);
        let speed = before.angle_to(attitude) / delta.max(1e-3) / WINGS_SPEED;
        let to_the_left = (before.inverse() * attitude).y.signum() * speed;
        let side = 0.4 * to_the_left.clamp(-1.0, 1.0);
        let speed = speed + self.travel.speed().length() / FLIGHT_SPEED;
        let goal = Vector2::new(speed - side, speed + side);
        let follow = |now: f32, goal: f32| {
            let goal = goal.clamp(0.0, 1.0);
            let rate = if goal > now { WINGS_RISE } else { WINGS_FALL };
            eased(now, goal, rate, delta)
        };
        self.wings = Vector2::new(follow(self.wings.x, goal.x), follow(self.wings.y, goal.y));
        let (left, right) = (self.wings.x * WINGS, self.wings.y * WINGS);
        self.left_wing.set_rotation(Vector3::new(0.0, left, 0.0));
        self.right_wing.set_rotation(Vector3::new(0.0, -right, 0.0));
    }
}

/// Its attitude while it flies forward to the side at this speed, as the user sees it: in profile, with its nose lowered.
fn heading(flight: Vector2, to_the_right: bool) -> Basis {
    let side = if to_the_right { FRAC_PI_2 } else { -FRAC_PI_2 };
    let dive = DIVE * flight.length() / (FLIGHT_SPEED + flight.length());
    Basis::from_euler(EulerOrder::YXZ, Vector3::new(dive, side, 0.0))
}

/// How it turns and leans while it hovers at this speed, as the user sees it.
fn leaning(flight: Vector2) -> Basis {
    let part = flight / (FLIGHT_SPEED + flight.length());
    let turn = Vector3::new(-part.y, part.x, -part.x) * FLIGHT;
    let axis = turn.try_normalized().unwrap_or(Vector3::UP);
    Basis::from_axis_angle(axis, turn.length())
}

/// How far it turns to its left and down to look at something that the user sees that far to the right and up of it, when the user has turned it like this.
pub(super) fn turned_to(place: Vector2, turned: Basis) -> Vector2 {
    let seen = Vector3::new(place.x, place.y, NOTICED).normalized();
    let ahead = turned.transposed() * seen;
    let to_the_left = ahead.x.atan2(ahead.z);
    let down = -ahead.y.clamp(-1.0, 1.0).asin();
    Vector2::new(to_the_left, down).clamp(-NOTICING_LIMIT, NOTICING_LIMIT)
}
