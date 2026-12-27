//! The settings in a window of their own, for users who see the mascot or nothing at all.

use std::time::Duration;

use godot::classes::window::Flags;
use godot::classes::{INode, Os};
use godot::obj::Singleton;
use godot::prelude::*;
use riggy_domain::messages::Event;
use riggy_domain::ports::{CoreLink, WindowManager};

use super::SettingsPanel;
use crate::habitat::{draw_at, window_number};
use crate::start;

const SIZE: Vector2i = Vector2i::new(1040, 760);
const SMALLEST: Vector2i = Vector2i::new(760, 480);
const RATE: i32 = 60;

#[derive(GodotClass)]
#[class(base = Node, init)]
struct SettingsWindow {
    base: Base<Node>,
    #[export]
    panel: OnEditor<Gd<SettingsPanel>>,
    #[init(val = OnReady::manual())]
    manager: OnReady<Box<dyn WindowManager>>,
    link: Option<Box<dyn CoreLink>>,
}

#[godot_api]
impl INode for SettingsWindow {
    fn ready(&mut self) {
        self.manager.init(start::window_manager());
        // Nothing is drawn while nothing changes.
        Os::singleton().set_low_processor_usage_mode(true);
        draw_at(RATE);
        if let Some(mut window) = self.base().get_window() {
            // Before the first picture it was the invisible window of the mascot.
            window.set_title("Riggy: Settings");
            window.set_transparent_background(false);
            window.set_flag(Flags::TRANSPARENT, false);
            window.set_flag(Flags::BORDERLESS, false);
            window.set_min_size(SMALLEST);
            window.set_size(SIZE);
            window.move_to_center();
            // Lists and colours open inside the window, as on a monitor of the room.
            window.set_embedding_subwindows(true);
        }
        match start::settings_link() {
            Ok(link) => self.link = Some(link),
            Err(err) => self.leave(&err.to_string()),
        }
    }

    fn process(&mut self, _delta: f64) {
        while let Some(link) = &mut self.link {
            match link.event(Duration::ZERO) {
                Ok(Some(Event::OpenSettings)) => self.come_to_front(),
                Ok(Some(event)) => self.panel.bind_mut().hear(&event),
                Ok(None) => break,
                Err(err) => self.leave(&err.to_string()),
            }
        }
        let colours = self.panel.bind().colours();
        let scheme = colours.scheme(self.manager.surroundings().scheme);
        self.panel.bind_mut().wear(scheme);
        let requests = self.panel.bind_mut().requests();
        let is_finished = self.panel.bind().is_finished();
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
        }
        if is_finished {
            self.leave("The setup is finished.");
        }
    }
}

impl SettingsWindow {
    fn leave(&mut self, reason: &str) {
        godot_print!("{reason}");
        self.link = None;
        self.base().get_tree().quit();
    }

    fn come_to_front(&self) {
        if let Some(window) = window_number() {
            self.manager.bring_forward(window);
        }
    }
}
