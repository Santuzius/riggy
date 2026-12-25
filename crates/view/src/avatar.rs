//! What every avatar can do, whatever it is and however it is built.

use riggy_domain::agent::AgentState;
use riggy_domain::look::Look;

pub trait AvatarRig {
    /// Behaves as fits what the agent does; `None` without an agent.
    fn show_mood(&mut self, mood: Option<AgentState>);
    /// Riggy starts or ends to speak. This lies on top of the mood.
    fn speak(&mut self, speaking: bool);
    /// The voice is this loud from now on, from 0 to 1.
    fn hear_voice(&mut self, level: f32);
    /// Makes no movements of its own and looks straight ahead, so that the user can turn it.
    fn hold_still(&mut self, still: bool);
    fn dress(&mut self, look: &Look);
}
