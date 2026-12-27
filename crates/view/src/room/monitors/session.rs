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
    chip: OnEditor<Gd<CanvasItem>>,
    /// Riggy's ring: the agent's Riggy has this colour.
    #[export]
    ring: OnEditor<Gd<CanvasItem>>,
    /// Has the colour of Riggy as well, or its own if the agent has no Riggy.
    #[export]
    line: OnEditor<Gd<CanvasItem>>,
    #[export]
    working: Color,
    #[export]
    waiting: Color,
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
    /// It has to be in the tree, where it finds its colours.
    pub fn describe(&mut self, session: &AgentSession, riggy: Option<Color>) {
        let (state, colour) = match session.state {
            AgentState::Working => ("Working", self.working),
            AgentState::Waiting => ("Waiting for a task", self.waiting),
            AgentState::Question => ("Has a question", self.question),
            AgentState::Plan => ("Plan ready", self.plan),
            AgentState::Done => ("Done", self.done),
        };
        self.name_label.set_text(&session.name);
        self.state_label.set_text(state);
        self.text_label.set_text(&session.text);
        self.chip.set_self_modulate(colour);
        self.ring.set_visible(riggy.is_some());
        if let Some(riggy) = riggy {
            self.ring.set_self_modulate(riggy);
        }
        let own = self.base().get_theme_color("line");
        self.line.set_self_modulate(riggy.unwrap_or(own));
    }
}
