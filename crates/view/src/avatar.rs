//! What every avatar can do, whatever it is and however it is built.

use riggy_domain::agent::AgentState;
use riggy_domain::look::Look;

/// Where an avatar looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gaze {
    /// Here and there, as it likes.
    Around,
    User,
}

pub trait AvatarRig {
    /// Behaves as fits what the agent does; `None` without an agent.
    fn show_mood(&mut self, mood: Option<AgentState>);
    fn look(&mut self, gaze: Gaze);
    /// The voice is this loud from now on, from 0 to 1.
    fn hear_voice(&mut self, level: f32);
    fn dress(&mut self, look: &Look);
}
