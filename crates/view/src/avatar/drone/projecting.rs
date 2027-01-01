//! The hologram above the drone and the light that carries it.

use godot::classes::mesh::ArrayType;
use godot::classes::{MeshInstance3D, Node3D};
use godot::prelude::*;

use super::shining::Lights;
use super::{DIM, Drone};
use crate::hologram::pictures::{Picture, signs};
use crate::hologram::{Shown, projection};
use crate::motion::eased;

/// How long it takes to draw the small sign, in seconds.
const HINT_DRAWN: f32 = 0.6;
/// How much brighter the main hologram is in front of a white screen than on a dark desktop, as a part of its usual light, and how fast it gets there.
const BRIGHTER: f32 = 1.0;
const BRIGHTER_RATE: f32 = 2.0;
/// How fast the light follows a voice that gets louder or quieter.
const VOICE_RISE: f32 = 25.0;
const VOICE_FALL: f32 = 10.0;
/// How bright the main hologram is while Riggy speaks, between two words and at the loudest; 1 is their usual light.
const VOICE_LIGHT: (f32, f32) = (0.05, 2.2);
/// How fast the light changes between its usual strength and that of the voice.
const SPEAKING_RATE: f32 = 7.0;

impl Drone {
    /// Lets the main hologram show what belongs to what Riggy does, and follow the voice.
    pub(super) fn project(&mut self, delta: f32) {
        self.hologram.show(self.act(), self.speaking);
        if let Some(picture) = self.hologram.after(delta) {
            let projectors = projectors(&self.ring);
            projected(&picture, &mut self.picture, &mut self.rays, projectors);
            self.see(0, picture);
        }
        let now = self.lights;
        let rate = if self.voice_goal > now.voice {
            VOICE_RISE
        } else {
            VOICE_FALL
        };
        let part = |on: bool| f32::from(u8::from(on));
        let follow = |now: f32, goal: f32, rate: f32| {
            let next = eased(now, goal, rate, delta);
            // Comes to rest at some time, so that nothing has to be set any more.
            if (next - goal).abs() < 1e-3 {
                goal
            } else {
                next
            }
        };
        let lights = Lights {
            voice: follow(now.voice, self.voice_goal, rate),
            speaking: follow(now.speaking, part(self.speaking), SPEAKING_RATE),
            drawn: self.hologram.drawn(),
            turning: self.hologram.shown() == Shown::Loading,
            brighter: follow(
                now.brighter,
                ((self.light - DIM) / (1.0 - DIM)).clamp(0.0, 1.0),
                BRIGHTER_RATE,
            ),
        };
        if lights != now {
            self.lights = lights;
            self.shine();
        }
    }

    /// Lets the small sign appear and disappear. Its light is constant.
    pub(super) fn give_hint(&mut self, delta: f32) {
        let hint = self.mood.hint();
        if hint != self.hinted {
            self.hinted = hint;
            self.hint_drawn = 0.0;
            let sign = hint.and_then(signs::of);
            self.hint.set_visible(sign.is_some());
            let sign = sign.map(signs::small).unwrap_or_default();
            if !sign.is_empty() {
                let projectors = projectors(&self.ring);
                projected(&sign, &mut self.hint, &mut self.hint_rays, projectors);
            }
            self.see(1, sign);
        } else if self.hint_drawn >= 1.0 {
            return;
        }
        self.hint_drawn = (self.hint_drawn + delta / HINT_DRAWN).min(1.0);
        let drawn = self.hint_drawn.to_variant();
        for mesh in [&mut self.hint, &mut self.hint_rays] {
            mesh.set_instance_shader_parameter("drawn", &drawn);
        }
    }

    /// The hologram shows something else from now on.
    fn see(&mut self, number: usize, picture: Picture) {
        self.seen[number] = picture;
        for (goal, (lid, is_upper)) in self
            .lid_goals
            .iter_mut()
            .zip(self.lids.iter().zip([true, false]))
        {
            let limits = self.seen.iter().map(|seen| lid.limit(seen, is_upper));
            *goal = limits.fold(f32::INFINITY, f32::min);
        }
    }

    /// How bright the main hologram is; 1 is its usual light.
    pub(super) fn hologram_strength(&self) -> f32 {
        let (dark, bright) = VOICE_LIGHT;
        let voice = dark + (bright - dark) * self.lights.voice;
        let surroundings = 1.0 + BRIGHTER * self.lights.brighter;
        self.look.common.holo_strength * surroundings * (1.0 + (voice - 1.0) * self.lights.speaking)
    }
}

/// Shows a picture, and the light on its way there.
fn projected(
    picture: &Picture,
    on: &mut Gd<MeshInstance3D>,
    rays: &mut Gd<MeshInstance3D>,
    projectors: [Vector3; 3],
) {
    on.set_mesh(&projection::picture(picture));
    rays.set_mesh(&projection::rays(picture, projectors));
}

/// Where the light of the projectors comes from while their ring is in the middle of its way.
fn projectors(ring: &Gd<Node3D>) -> [Vector3; 3] {
    ["projector_0", "projector_1", "projector_2"]
        .map(|name| ring.get_node_as::<Node3D>(name).get_position())
}

/// All corners of a mesh in the space of its origin, turned upside down if `side` is negative.
pub(super) fn corners(mesh: &Gd<MeshInstance3D>, side: f32) -> Vec<Vector3> {
    let Some(mesh) = mesh.get_mesh() else {
        return Vec::new();
    };
    let surfaces = 0..mesh.get_surface_count();
    let corners = surfaces.flat_map(|surface| {
        let arrays = mesh.surface_get_arrays(surface);
        let corners = arrays.at(ArrayType::VERTEX.ord() as usize);
        corners.to::<PackedVector3Array>().to_vec()
    });
    corners
        .map(|corner| Vector3::new(corner.x, side * corner.y, corner.z))
        .collect()
}
