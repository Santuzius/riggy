//! The lights that shine on an avatar, as strong as its surroundings need them.

use godot::classes::light_3d::Param;
use godot::classes::{Environment, Light3D, Node3D};
use godot::prelude::*;

/// Lights of a scene, whose strength 1 is the one they have there.
pub struct Lights {
    lights: Vec<(Gd<Light3D>, f32)>,
    /// Gives the even light, if that belongs to them.
    environment: Option<(Gd<Environment>, f32)>,
}

impl Lights {
    /// Those directly below `parent`.
    pub fn below(parent: &Gd<Node3D>, environment: Option<Gd<Environment>>) -> Self {
        let lights = parent.get_children();
        let lights = lights.iter_shared().filter_map(|node| {
            let light = node.try_cast::<Light3D>().ok()?;
            let energy = light.get_param(Param::ENERGY);
            Some((light, energy))
        });
        Self {
            lights: lights.collect(),
            environment: environment.map(|environment| {
                let energy = environment.get_ambient_light_energy();
                (environment, energy)
            }),
        }
    }

    pub fn set_strength(&mut self, strength: f32) {
        for (light, energy) in &mut self.lights {
            light.set_param(Param::ENERGY, *energy * strength);
        }
        if let Some((environment, energy)) = &mut self.environment {
            environment.set_ambient_light_energy(*energy * strength);
        }
    }

    /// Lets them shine on this layer alone, through everything that is on others.
    pub fn aim_at_layer(&mut self, layer: u32) {
        for (light, _) in &mut self.lights {
            light.set_cull_mask(layer);
            light.set_shadow_caster_mask(layer);
        }
    }
}
