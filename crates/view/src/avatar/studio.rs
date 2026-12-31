//! The lights around an avatar that is in no room: on the desktop and in the settings.

use godot::classes::{INode3D, Node3D, StyleBoxFlat, WorldEnvironment};
use godot::prelude::*;
use riggy_domain::light::{Light, SideLight};
use riggy_domain::screens::Scheme;

use super::lights::{Lights, SideLights};

/// How much stronger the colours of the light from the sides are, which are greyish on average.
const VIVID: f32 = 1.6;
/// How bright dark and light surroundings are if nobody tells what is there; 1 is a white screen.
const SURROUNDINGS: (f32, f32) = (0.05, 0.7);

#[derive(GodotClass)]
#[class(base = Node3D, init)]
pub struct Studio {
    base: Base<Node3D>,
    /// The lamps, and the world with the even light.
    #[export]
    lights: OnEditor<Gd<Node3D>>,
    #[export]
    world: OnEditor<Gd<WorldEnvironment>>,
    /// How much stronger they are in light surroundings, where an avatar would look dark otherwise.
    #[export]
    #[init(val = 1.0)]
    light_on_light: f32,
    /// Those in the colours of the surroundings.
    #[export]
    side_lights: OnEditor<Gd<Node3D>>,
    #[init(val = OnReady::manual())]
    shining: OnReady<Lights>,
    #[init(val = OnReady::manual())]
    side_shining: OnReady<SideLights>,
    /// The surroundings it has the light for now, and the light that comes from them, if that is known.
    #[init(val = Scheme::Dark)]
    scheme: Scheme,
    seen: Option<SideLight>,
}

#[godot_api]
impl INode3D for Studio {
    fn ready(&mut self) {
        self.shining
            .init(Lights::below(&self.lights, self.world.get_environment()));
        self.side_shining.init(SideLights::below(&self.side_lights));
    }
}

impl Studio {
    /// Goes on fading to the light of these surroundings. `seen` is what shines from the sides, if anything does.
    pub fn go_on(&mut self, scheme: Scheme, seen: Option<SideLight>, delta: f32) {
        if scheme != self.scheme {
            self.scheme = scheme;
            self.shining.set_strength(match scheme {
                Scheme::Dark => 1.0,
                Scheme::Light => self.light_on_light,
            });
        }
        self.seen = seen;
        let light = seen.unwrap_or_default().vivid(VIVID);
        self.side_shining.fade(light, delta);
    }

    /// How much light is around the avatar; 1 is that of a white screen.
    pub fn brightness(&self) -> f32 {
        let (dark, light) = SURROUNDINGS;
        let usual = match self.scheme {
            Scheme::Dark => dark,
            Scheme::Light => light,
        };
        self.seen.map_or(usual, |seen| seen.brightness())
    }
}

/// The light of a ground with one colour.
pub fn light_of(ground: &Gd<StyleBoxFlat>) -> Light {
    let colour = ground.get_bg_color().srgb_to_linear();
    [colour.r, colour.g, colour.b]
}
