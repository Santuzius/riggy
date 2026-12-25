//! The camera of the room: what the user looks at, how close, and how the picture follows the mouse.

use godot::classes::Camera3D;
use godot::prelude::*;

use super::ride::{Pose, Ride};
use crate::motion::eased;

/// How far the camera moves to the side and up with the mouse, in metres, and how fast it follows.
const PARALLAX: Vector2 = Vector2::new(0.16, 0.08);
const PARALLAX_RATE: f32 = 3.0;

/// What the user looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    Room,
    Monitor(usize),
}

pub struct Eye {
    camera: Gd<Camera3D>,
    sight: Sight,
    /// How far the user has zoomed in, from 0 for the whole room to 1 for the closest picture.
    closeness: f32,
    /// None until it stands somewhere.
    ride: Option<Ride>,
    /// Where the mouse is, from -1 to 1 to the right and up, and how far the camera has followed it.
    mouse: Vector2,
    aside: Vector2,
}

impl Eye {
    pub fn new(camera: Gd<Camera3D>) -> Self {
        Self {
            camera,
            sight: Sight::Room,
            closeness: 0.0,
            ride: None,
            mouse: Vector2::ZERO,
            aside: Vector2::ZERO,
        }
    }

    pub fn sight(&self) -> Sight {
        self.sight
    }

    pub fn closeness(&self) -> f32 {
        self.closeness
    }

    /// Looks at the whole room from now on and stands there at once.
    pub fn open(&mut self, overview: Option<Pose>) {
        self.sight = Sight::Room;
        self.closeness = 0.0;
        self.ride = overview.map(Ride::at);
    }

    /// Returns whether that is something else than before, so that the camera needs another goal.
    pub fn look_at(&mut self, sight: Sight) -> bool {
        std::mem::replace(&mut self.sight, sight) != sight
    }

    /// Changes how close the picture is by this part of the whole way. Returns whether the camera needs another goal.
    pub fn zoom(&mut self, part: f32) -> bool {
        let closeness = (self.closeness + part).clamp(0.0, 1.0);
        self.sight == Sight::Room && std::mem::replace(&mut self.closeness, closeness) != closeness
    }

    /// Rides there from where it stands.
    pub fn head_for(&mut self, goal: Pose) {
        if let Some(ride) = &mut self.ride {
            ride.head_for(goal);
        }
    }

    /// The mouse is there now, from -1 to 1 to the right and up.
    pub fn follow(&mut self, mouse: Vector2) {
        self.mouse = mouse;
    }

    pub fn go_on(&mut self, delta: f32) {
        let Some(ride) = &mut self.ride else {
            return;
        };
        ride.go_on(delta);
        let pose = ride.pose();
        // In front of a monitor the picture stays still.
        let goal = if self.sight == Sight::Room {
            self.mouse * PARALLAX
        } else {
            Vector2::ZERO
        };
        self.aside.x = eased(self.aside.x, goal.x, PARALLAX_RATE, delta);
        self.aside.y = eased(self.aside.y, goal.y, PARALLAX_RATE, delta);
        let mut place = pose.transform();
        place.origin += place.basis * Vector3::new(self.aside.x, self.aside.y, 0.0);
        self.camera.set_global_transform(place);
        self.camera.set_fov(pose.opening);
    }

    pub fn is_riding(&self) -> bool {
        self.ride.is_some_and(|ride| !ride.rests())
    }

    /// None until it stands somewhere.
    pub fn rotation(&self) -> Option<Quaternion> {
        Some(self.ride?.pose().rotation)
    }

    pub fn position(&self) -> Vector3 {
        self.camera.get_global_position()
    }

    /// Where the ray through this point of the window starts, and its direction with the length 1.
    pub fn ray(&self, point: Vector2) -> (Vector3, Vector3) {
        let from = self.camera.project_ray_origin(point);
        (from, self.camera.project_ray_normal(point))
    }
}
