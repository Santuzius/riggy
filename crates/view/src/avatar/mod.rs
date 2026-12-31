//! What every avatar can do, whatever it is and however it is built.

pub mod camera;
mod drone;
mod iris;
mod lids;
mod lights;
mod mood;
mod performance;
mod studio;
mod sway;

use godot::prelude::{Color, Vector2};
use riggy_domain::agent::Present;
use riggy_domain::look::Look;

pub use self::lights::{Lights, SideLights};
pub use self::mood::Act;
pub use self::performance::Performance;
pub use self::studio::{Studio, light_of};

/// How an avatar crosses the screen. Speeds point to the right and up, as the user sees it, in the avatar's own sizes per second.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Travel {
    /// Keeps looking at the user and moves sideways; with the speed zero it stays where it is.
    Hovering(Vector2),
    /// Turns to where it flies and moves forward.
    Flying {
        speed: Vector2,
        to_the_right: bool,
        /// It leaves the user: first it stops what it was at.
        leaves: bool,
    },
}

/// What catches the eye of an avatar.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Noticed {
    /// To the right and up, as the user sees it, in the avatar's own sizes.
    pub place: Vector2,
    /// How fast the avatar turns to it; 1 is as designed.
    pub speed: f32,
}

impl Default for Travel {
    fn default() -> Self {
        Self::Hovering(Vector2::ZERO)
    }
}

impl Travel {
    pub fn speed(self) -> Vector2 {
        match self {
            Self::Hovering(speed) | Self::Flying { speed, .. } => speed,
        }
    }
}

/// The light an avatar gives off to what is around it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glow {
    pub colour: Color,
    /// 1 is its usual light.
    pub strength: f32,
}

pub trait AvatarRig {
    /// Behaves as fits what the agent does; `None` without an agent.
    fn work_for(&mut self, agent: Option<&Present>);
    /// Whether there is more to see than its usual floating, so that it needs more pictures per second.
    fn is_lively(&self) -> bool;
    /// Riggy starts or ends to speak. This lies on top of what the agent does.
    fn speak(&mut self, speaking: bool);
    /// The voice is this loud from now on, from 0 to 1.
    fn hear_voice(&mut self, level: f32);
    /// Makes no movements of its own and looks straight ahead, so that the user can turn it.
    fn hold_still(&mut self, still: bool);
    /// Is carried over the screen like this.
    fn travel(&mut self, travel: Travel);
    /// Something is there that catches its eye while it is idle.
    fn notice(&mut self, noticed: Option<Noticed>);
    /// Whether it has turned far enough to where it flies to set off.
    fn is_on_course(&self) -> bool;
    fn dress(&mut self, look: &Look);
    /// This much light is around it from now on; 1 is that of a white screen.
    fn see_light(&mut self, amount: f32);
    fn glow(&self) -> Glow;
}
