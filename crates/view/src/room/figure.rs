//! A Riggy in the room: where it floats, where it looks and the light it casts. The avatar itself knows nothing of the room.

use godot::classes::light_3d::Param;
use godot::classes::{Decal, Node3D, OmniLight3D, VisualInstance3D};
use godot::prelude::*;
use riggy_domain::light::{SideLight, brightness};

use super::scene::Spot;
use crate::avatar::{AvatarRig, Glow, Lights, Performance, SideLights, Travel};
use crate::motion::{Glide, Turn};

/// How fast it floats to another spot and turns to the user.
const FLOAT_RATE: f32 = 2.5;
/// The radius of its round body without the antennas, in its own size.
const BODY: f32 = 0.9;

/// Each Riggy is on a layer of its own: its lights leave the room and the other Riggy alone. Layer 4 is for the monitors.
pub const HOME_LAYER: u32 = 2;
pub const SECOND_LAYER: u32 = 8;
/// How much brighter its lights are than on the desktop, because the picture of the room is darkened (`tonemap_exposure` in `rooms/space.tscn`).
const BRIGHTER: f32 = 1.0 / 0.55;

pub struct Figure {
    root: Gd<Node3D>,
    node: Gd<Node3D>,
    /// The lights it has on the desktop too. As there, they stay where they are for the user, however Riggy is turned.
    lights: Gd<Node3D>,
    /// The light of the room at the place where it is.
    side_lights: Gd<Node3D>,
    side_shining: SideLights,
    /// How much of it falls into its eye.
    brightness: f32,
    /// The light that its hologram casts on the room, and how bright it is for the usual hologram.
    light: Gd<OmniLight3D>,
    energy: f32,
    glow: Glow,
    /// Falls straight down from it.
    shadow: Gd<Decal>,
    /// Where it floats. None until it has got its first spot.
    spot: Option<[Glide; 3]>,
    /// Where it looks by itself, and how the user has turned it away from there.
    facing: Option<Quaternion>,
    turn: Turn,
}

impl Figure {
    /// `strength` is how strong its lights are in this room, compared with a dark desktop.
    pub fn new(root: Gd<Node3D>, strength: f32, layer: u32) -> Self {
        let node = root.get_node_as::<Node3D>("Riggy");
        let lights = root.get_node_as::<Node3D>("Lights");
        let side_lights = root.get_node_as::<Node3D>("SideLights");
        let light = root.get_node_as::<OmniLight3D>("HologramLight");
        let shadow = root.get_node_as::<Decal>("Shadow");
        put_on_layer(&node.clone().upcast(), layer);
        let mut own = Lights::below(&lights, None);
        own.aim_at_layer(layer);
        own.set_strength(strength * BRIGHTER);
        let mut side_shining = SideLights::below(&side_lights);
        side_shining.aim_at_layer(layer);
        Self {
            root,
            node,
            lights,
            side_lights,
            side_shining,
            brightness: 0.0,
            energy: light.get_param(Param::ENERGY),
            light,
            glow: Glow::default(),
            shadow,
            spot: None,
            facing: None,
            turn: Turn::default(),
        }
    }

    pub fn performance(&self) -> Performance {
        let avatar = self
            .node
            .clone()
            .try_dynify::<dyn AvatarRig>()
            .expect("Riggy implements AvatarRig");
        Performance::new(avatar)
    }

    pub fn set_visible(&mut self, visible: bool) {
        self.root.set_visible(visible);
    }

    pub fn remove(mut self) {
        self.root.hide();
        self.root.queue_free();
    }

    /// Lets it float to its spot and look at the user, whose eye is there.
    pub fn go_on(&mut self, home: Spot, eye: Vector3, delta: f32) {
        let goal = home.place.to_array();
        let spot = self.spot.get_or_insert_with(|| goal.map(Glide::at));
        for (glide, goal) in spot.iter_mut().zip(goal) {
            *glide = glide.towards(goal, FLOAT_RATE, delta);
        }
        let position = Vector3::from_array(spot.map(|glide| glide.place));
        let size = self.node.get_scale();
        let to_eye = eye - position;
        // Only so far up and down that it does not tip over when the camera is close.
        let level = Vector2::new(to_eye.x, to_eye.z).length().max(0.5);
        let height = to_eye.y.clamp(-0.6 * level, 0.6 * level);
        let gaze = Vector3::new(to_eye.x, height, to_eye.z);
        if gaze.length() < 0.1 {
            return;
        }
        let looks = Basis::looking_at_ex(gaze)
            .use_model_front(true)
            .done()
            .get_quaternion();
        let before = self.facing.unwrap_or(looks);
        let facing = before.slerp(looks, 1.0 - (-FLOAT_RATE * delta).exp());
        self.facing = Some(facing);
        let upright = Transform3D::new(Basis::from_quaternion(facing), position);
        self.lights.set_global_transform(upright);
        self.side_lights.set_global_transform(upright);
        let from = |side: Vector3| home.light.from((facing * side).to_array());
        let light = SideLight {
            left: from(Vector3::LEFT),
            right: from(Vector3::RIGHT),
            above: from(Vector3::UP),
            below: from(Vector3::DOWN),
        };
        self.side_shining.fade(light, delta);
        self.brightness = brightness(from(Vector3::BACK));
        let turned = Basis::from_quaternion(facing) * self.turn.basis();
        let basis = turned * Basis::from_scale(size);
        self.node
            .set_global_transform(Transform3D::new(basis, position));
        let front = turned.col_c() * size.x;
        self.light.set_global_position(position + front);
        self.shadow.set_global_position(position);
    }

    /// How much light of the room falls into its eye while it looks at the user.
    pub fn brightness(&self) -> f32 {
        self.brightness
    }

    /// The user turns it with the mouse, which has gone this far.
    pub fn turn_by(&mut self, pixels: Vector2) {
        self.turn = self.turn.by(pixels);
    }

    /// How it moves as a camera with this rotation sees it.
    pub fn travel(&self, camera: Quaternion) -> Travel {
        let Some(spot) = &self.spot else {
            return Travel::default();
        };
        let seen = camera.inverse() * Vector3::from_array(spot.map(Glide::speed));
        // In its own sizes; while it rests on its spot it does not move at all.
        let speed = Vector2::new(seen.x, seen.y) / self.node.get_scale().x;
        if speed.length() < 0.05 {
            return Travel::default();
        }
        Travel::Hovering(speed)
    }

    /// How far along a ray Riggy itself is hit. `along` has the length 1.
    pub fn hit(&self, from: Vector3, along: Vector3) -> Option<f32> {
        if !self.root.is_visible() {
            return None;
        }
        let radius = BODY * self.node.get_scale().x;
        hit_ball(from, along, self.node.get_global_position(), radius)
    }

    /// Its hologram gives off this light.
    pub fn light_up(&mut self, glow: Glow) {
        if glow == self.glow {
            return;
        }
        self.glow = glow;
        self.light.set_color(glow.colour);
        self.light
            .set_param(Param::ENERGY, self.energy * glow.strength);
    }
}

/// The first hit of a ray on a ball. `along` has the length 1.
fn hit_ball(from: Vector3, along: Vector3, middle: Vector3, radius: f32) -> Option<f32> {
    let way = middle - from;
    let ahead = way.dot(along);
    let offset = radius * radius - (way - along * ahead).length_squared();
    if offset < 0.0 {
        return None;
    }
    let half = offset.sqrt();
    (ahead + half >= 0.0).then_some((ahead - half).max(0.0))
}

/// Everything that can be seen below `node`.
fn put_on_layer(node: &Gd<Node>, layer: u32) {
    if let Ok(mut seen) = node.clone().try_cast::<VisualInstance3D>() {
        seen.set_layer_mask(layer);
    }
    for child in node.get_children().iter_shared() {
        put_on_layer(&child, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mouse_hits_a_ball_only_inside_its_outline() {
        let eye = Vector3::new(0.0, 1.0, 0.0);
        let middle = Vector3::new(4.0, 1.0, 0.0);
        let towards = |y: f32| Vector3::new(4.0, y, 0.0).normalized();
        assert_eq!(hit_ball(eye, towards(0.0), middle, 0.5), Some(3.5));
        assert!(hit_ball(eye, towards(0.49), middle, 0.5).is_some());
        assert!(hit_ball(eye, towards(0.52), middle, 0.5).is_none());
        assert!(hit_ball(eye, -towards(0.0), middle, 0.5).is_none());
    }
}
