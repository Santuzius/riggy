//! The root of the scene: listens to the core and passes its events on.

use std::time::Duration;

use godot::classes::{AnimationPlayer, INode3D, Node3D};
use godot::prelude::*;
use riggy_domain::messages::Event;
use riggy_domain::ports::CoreLink;

use crate::start;

/// The animation without an agent; the others are called like the agent's states.
const IDLE: &str = "idle";

#[derive(GodotClass)]
#[class(base = Node3D, init)]
struct Stage {
    base: Base<Node3D>,
    link: Option<Box<dyn CoreLink>>,
    /// Has one animation per state.
    #[export]
    states: OnEditor<Gd<AnimationPlayer>>,
}

#[godot_api]
impl INode3D for Stage {
    fn ready(&mut self) {
        self.states.play_ex().name(IDLE).done();
        match start::core_link() {
            Ok(link) => self.link = Some(link),
            Err(err) => self.leave(&err.to_string()),
        }
    }

    fn process(&mut self, _delta: f64) {
        while let Some(link) = &mut self.link {
            match link.event(Duration::ZERO) {
                Ok(Some(event)) => self.show(&event),
                Ok(None) => break,
                Err(err) => self.leave(&err.to_string()),
            }
        }
    }
}

impl Stage {
    fn show(&mut self, event: &Event) {
        if let Event::Shown(session) = event {
            let state = session
                .as_ref()
                .map_or(IDLE, |session| session.state.name());
            self.states.play_ex().name(state).done();
        }
    }

    /// Without the core there is nothing to show.
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }
}
