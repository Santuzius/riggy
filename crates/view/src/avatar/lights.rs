//! The lights that shine on an avatar, as strong as its surroundings need them.

use godot::classes::light_3d::Param;
use godot::classes::{Environment, Light3D, Node3D};
use godot::prelude::*;
use riggy_domain::light::{Light, SideLight};

use crate::motion::eased;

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

/// How fast the light from the sides follows what is there.
const FADE_RATE: f32 = 3.0;

/// Soft light from the sides, in the colours of what is around an avatar.
pub struct SideLights {
    /// From the left, the right, above and below, each with its strength in the scene for light of the amount 1.
    lights: [(Gd<Light3D>, f32); 4],
    amounts: [Light; 4],
}

impl SideLights {
    /// Those directly below `parent`, which are dark until they are told what to show.
    pub fn below(parent: &Gd<Node3D>) -> Self {
        let lights = ["Left", "Right", "Above", "Below"].map(|name| {
            let mut light = parent.get_node_as::<Light3D>(name);
            light.set_visible(false);
            let energy = light.get_param(Param::ENERGY);
            (light, energy)
        });
        Self {
            lights,
            amounts: Default::default(),
        }
    }

    /// Goes on fading to this light.
    pub fn fade(&mut self, goal: SideLight, delta: f32) {
        let goals = [goal.left, goal.right, goal.above, goal.below];
        for ((shown, goal), (light, energy)) in
            self.amounts.iter_mut().zip(goals).zip(&mut self.lights)
        {
            let before = *shown;
            for (amount, goal) in shown.iter_mut().zip(goal) {
                *amount = eased(*amount, goal, FADE_RATE, delta);
                if (*amount - goal).abs() < 1e-3 {
                    *amount = goal;
                }
            }
            if *shown == before {
                continue;
            }
            let strongest = shown.iter().copied().fold(0.0, f32::max);
            light.set_visible(strongest > 0.0);
            if strongest > 0.0 {
                let [r, g, b] = shown.map(|amount| amount / strongest);
                light.set_color(Color::from_rgb(r, g, b).linear_to_srgb());
                light.set_param(Param::ENERGY, *energy * strongest);
            }
        }
    }

    /// Lets them shine on this layer alone.
    pub fn aim_at_layer(&mut self, layer: u32) {
        for (light, _) in &mut self.lights {
            light.set_cull_mask(layer);
        }
    }
}
