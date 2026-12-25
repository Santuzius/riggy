//! The picture for an agent's session. How it looks is in `rooms/session.tscn`.

use godot::classes::{CanvasItem, IPanelContainer, Label, PanelContainer};
use godot::prelude::*;
use riggy_domain::agent::{AgentSession, AgentState};

#[derive(GodotClass)]
#[class(base = PanelContainer, init)]
pub struct SessionPicture {
    base: Base<PanelContainer>,
    #[export]
    name_label: OnEditor<Gd<Label>>,
    #[export]
    state_label: OnEditor<Gd<Label>>,
    #[export]
    text_label: OnEditor<Gd<Label>>,
    /// What has the colour of the state.
    #[export]
    accents: Array<Gd<CanvasItem>>,
    #[export]
    working: Color,
    #[export]
    question: Color,
    #[export]
    plan: Color,
    #[export]
    done: Color,
}

#[godot_api]
impl IPanelContainer for SessionPicture {}

impl SessionPicture {
    pub fn describe(&mut self, session: &AgentSession) {
        let (state, colour) = match session.state {
            AgentState::Working => ("Working", self.working),
            AgentState::Question => ("Has a question", self.question),
            AgentState::Plan => ("Plan ready", self.plan),
            AgentState::Done => ("Done", self.done),
        };
        self.name_label.set_text(&session.name);
        self.state_label.set_text(state);
        self.text_label.set_text(&session.text);
        for mut accent in self.accents.iter_shared() {
            accent.set_self_modulate(colour);
        }
    }
}
