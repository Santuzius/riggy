//! The lights and colours of the drone.

use godot::classes::MeshInstance3D;
use godot::prelude::*;
use riggy_domain::look::Rgb;

use super::Drone;

/// The main hologram's light at one moment, everything from 0 to 1.
#[derive(Clone, Copy, Default, PartialEq)]
pub(super) struct Lights {
    pub(super) voice: f32,
    /// How much the light follows the voice.
    pub(super) speaking: f32,
    pub(super) drawn: f32,
    pub(super) turning: bool,
    /// How much of the additional light it has that its surroundings call for.
    pub(super) brighter: f32,
}

impl Drone {
    /// Sets the light of the main hologram. All other lights are constant.
    pub(super) fn shine(&mut self) {
        let lights = self.lights;
        let values = [
            ("holo_strength", self.hologram_strength()),
            ("drawn", lights.drawn),
            ("turning", f32::from(u8::from(lights.turning))),
        ];
        for mesh in [&mut self.picture, &mut self.rays] {
            for (name, value) in values {
                mesh.set_instance_shader_parameter(name, &value.to_variant());
            }
        }
    }

    /// Sets a value of `look.gdshaderinc` for this drone only.
    pub(super) fn set_look(&mut self, name: &str, value: &Variant) {
        for mesh in &mut self.meshes {
            mesh.set_instance_shader_parameter(name, value);
        }
    }
}

/// All meshes below `node`.
pub(super) fn meshes(node: &Gd<Node>) -> Vec<Gd<MeshInstance3D>> {
    let own = node.clone().try_cast::<MeshInstance3D>().ok();
    let children = node.get_children();
    own.into_iter()
        .chain(children.iter_shared().flat_map(|child| meshes(&child)))
        .collect()
}

/// The colour as the shaders calculate with it.
pub(super) fn linear(colour: Rgb) -> Vector3 {
    let [red, green, blue] = colour.channels();
    let linear = Color::from_rgb(red, green, blue).srgb_to_linear();
    Vector3::new(linear.r, linear.g, linear.b)
}
