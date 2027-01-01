//! Where the drone looks: its eye, iris and lids.

use godot::prelude::*;
use riggy_domain::agent::AgentState;

use super::{Drone, Optics};
use crate::avatar::camera::eye_in_front;
use crate::avatar::lids;
use crate::avatar::{Act, Noticed};
use crate::hologram::Shown;
use crate::motion::eased;

/// How much smaller the ring is when the camera looks as far as it can: the further away something is, the less of it the camera sees.
const RING_SHRINKS: f32 = 0.3;
/// How large it is beside a small sign, compared with its usual size.
const RING_BESIDE_HINT: f32 = 0.85;
/// How fast the limits of the eyelids follow another picture, and how far up or down Riggy may be seen from for them, in radians.
const LIDS_RATE: f32 = 9.0;
const LIDS_SEEN_FROM: f32 = 0.35;

impl Drone {
    /// What catches its eye, if it has time for it.
    pub(super) fn follows(&self) -> Option<Noticed> {
        let is_free = self.act() == Act::Idle && !self.is_held();
        self.noticed.filter(|_| is_free)
    }

    /// Moves the camera to where it sees best what Riggy looks at, and draws the hologram for the user on the glass.
    pub(super) fn focus(&mut self, delta: f32) {
        self.focus = self.focus.towards(self.sight, delta);
        let user = self.user().map(|user| self.base().to_local(user));
        let eye = eye_in_front(user.unwrap_or(Vector3::BACK));
        let size = match (self.hologram.shown(), self.hinted) {
            (Shown::Picture, _) => 1.0,
            (_, None) => 1.0 - RING_SHRINKS * self.focus.place,
            (_, Some(_)) => RING_BESIDE_HINT * (1.0 - RING_SHRINKS * self.focus.place),
        };
        let now = Optics {
            eye,
            focus: self.focus.place,
            size,
        };
        if self.optics.replace(now) == Some(now) {
            return;
        }
        let turned = Vector3::new(0.0, 0.0, self.focus.turn());
        self.ring.set_rotation(turned);
        self.barrel
            .set_position(Vector3::new(0.0, 0.0, self.focus.front()));
        for mesh in [&mut self.picture, &mut self.rays] {
            mesh.set_instance_shader_parameter("size", &now.size.to_variant());
        }
        for mesh in [&mut self.rays, &mut self.hint_rays] {
            mesh.set_instance_shader_parameter("focus", &now.focus.to_variant());
        }
        for mesh in [
            &mut self.picture,
            &mut self.rays,
            &mut self.hint,
            &mut self.hint_rays,
        ] {
            mesh.set_instance_shader_parameter("eye", &now.eye.to_variant());
        }
    }

    /// Lets the iris follow the light, the focus and what the agent has to tell.
    pub(super) fn open_iris(&mut self, delta: f32) {
        let act = self.mood.act();
        let is_news = matches!(
            act,
            Act::Shows(AgentState::Question | AgentState::Plan | AgentState::Done)
        );
        if act != self.acted && is_news {
            self.iris.surprise(self.look.common.movement.min(1.0));
        }
        self.acted = act;
        let opening = self.iris.after(self.light, self.focus, delta);
        if opening != self.opening {
            self.opening = opening;
            self.lens
                .set_instance_shader_parameter("opening", &opening.to_variant());
        }
    }

    /// Where the camera of the scene is, through which the user sees it.
    fn user(&self) -> Option<Vector3> {
        let camera = self.base().get_viewport()?.get_camera_3d()?;
        Some(camera.get_global_position())
    }

    /// Stops the eyelids before they cover the hologram. Runs after their animations (`process_priority` in `riggy.tscn`).
    pub(super) fn hold_lids(&mut self, delta: f32) {
        let user = self.user().map(|user| self.body.to_local(user));
        let user = user.unwrap_or(Vector3::BACK);
        let seen_from = user.y.atan2(user.z).clamp(-LIDS_SEEN_FROM, LIDS_SEEN_FROM);
        let before = self.lid_limits.unwrap_or(self.lid_goals);
        let mut limits = before;
        for (limit, goal) in limits.iter_mut().zip(self.lid_goals) {
            *limit = eased(*limit, goal, LIDS_RATE, delta);
        }
        self.lid_limits = Some(limits);
        let lids = [(&mut self.upper_lid, 1.0), (&mut self.lower_lid, -1.0)];
        for ((lid, side), limit) in lids.into_iter().zip(limits) {
            let limit = lids::seen_from(limit, side * seen_from);
            let mut rotation = lid.get_rotation();
            if side * rotation.x > limit {
                rotation.x = side * limit;
                lid.set_rotation(rotation);
            }
        }
    }
}
