//! The settings in a window of their own, for users who see the mascot or nothing at all.

use std::time::Duration;

use godot::classes::window::Flags;
use godot::classes::{DisplayServer, INode, Os};
use godot::obj::Singleton;
use godot::prelude::*;
use riggy_domain::messages::Event;
use riggy_domain::ports::{CoreLink, WindowManager};
use riggy_domain::screens::Area;

use super::SettingsPanel;
use crate::start;
use crate::window::{draw_at, window_number};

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
            // Lists and colours open inside the window.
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
        let surroundings = self.manager.surroundings();
        let scheme = colours.scheme(surroundings.scheme);
        self.panel.bind_mut().wear(scheme);
        let display = DisplayServer::singleton();
        let (place, size) = (display.window_get_position(), display.window_get_size());
        let window = Area {
            x: place.x,
            y: place.y,
            width: size.x,
            height: size.y,
        };
        self.panel
            .bind_mut()
            .stand_in(window, &surroundings.screens);
        let requests = self.panel.bind_mut().requests();
        for request in requests {
            if let Some(link) = &mut self.link
                && let Err(err) = link.send(&request)
            {
                self.leave(&err.to_string());
            }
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
        if let Some(window) = window_number(0) {
            self.manager.bring_forward(window);
        }
    }
}
