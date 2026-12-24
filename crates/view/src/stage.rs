//! The root of the scene: listens to the core and passes its events on.

use std::time::Duration;

use godot::classes::{AnimationPlayer, INode3D, Node3D};
use godot::prelude::*;
use riggy_domain::messages::Event;
use riggy_domain::ports::CoreLink;
use riggy_domain::settings::View;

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
        match event {
            Event::Shown(session) => {
                let state = session
                    .as_ref()
                    .map_or(IDLE, |session| session.state.name());
                self.states.play_ex().name(state).done();
            }
            Event::View(settings) if settings.shown == View::Off => {
                self.leave("Riggy is not shown any more");
            }
            _ => {}
        }
    }

    /// Without the core there is nothing to show.
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }
}
