//! What a mascot notices around it: windows, light and the pointer.

use godot::classes::RenderingServer;
use godot::prelude::*;
use riggy_domain::screens::{Area, Scheme};

use super::MascotWindow;
use super::handling::whole;
use crate::avatar::Noticed;

/// How far the desktop shines on Riggy: the side of the square around it that counts, in its own sizes.
const SHINING: f32 = 1.8;

impl MascotWindow {
    pub(crate) fn noticed(&self) -> Option<Noticed> {
        let speed = self.settings.as_ref()?.pointer_speed;
        self.noticed.map(|place| Noticed { place, speed })
    }

    pub(crate) fn brightness(&self) -> f32 {
        self.studio.bind().brightness()
    }
}

impl MascotWindow {
    pub(super) fn watch_surroundings(&mut self) {
        let surroundings = self.windows.surroundings();
        if surroundings == self.surroundings {
            return;
        }
        if surroundings.locked != self.surroundings.locked {
            RenderingServer::singleton().set_render_loop_enabled(!surroundings.locked);
        }
        let moved = surroundings.screens != self.surroundings.screens;
        self.surroundings = surroundings;
        self.colour_bubble();
        if moved && !self.is_handled() {
            self.arrange();
        } else if moved && !self.by_hand && self.exit.is_none() {
            self.fly_home();
        }
    }

    /// Lets the desktop shine on Riggy, if the user wants that.
    pub(super) fn take_light(&mut self, delta: f32) {
        let is_wanted = self
            .settings
            .as_ref()
            .is_some_and(|kept| kept.desktop_light)
            && self.figure.is_visible()
            && !self.surroundings.locked;
        let area = is_wanted.then(|| {
            let side = (self.size * SHINING) as i32;
            Area::around(whole(self.middle()), side)
        });
        if area != self.lit_from {
            self.lit_from = area;
            self.desktop.watch(area);
        }
        let light = area.and_then(|_| self.desktop.light());
        // A desktop that does not say what colours it has is taken for a light one.
        let scheme = self.surroundings.scheme.unwrap_or(Scheme::Light);
        self.studio.bind_mut().go_on(scheme, light, delta);
    }

    /// Looks where the mouse pointer is, if the user wants that, unless it is on the bubble, which stays then. Only a Riggy that stays where it is does, so the area seldom changes.
    pub(super) fn look_around(&mut self, delta: f32) {
        let settings = self.settings.as_ref();
        let near = settings.map_or(0.0, |kept| kept.pointer_distance);
        let looks = settings.is_some_and(|kept| kept.look_at_pointer);
        let stays = self.figure.is_visible()
            && self.windows.rest()
            && self.entrance.is_none()
            && !self.is_handled()
            && !self.surroundings.locked;
        let middle = self.middle();
        let around = (stays && looks).then(|| {
            let side = (self.size * 2.0 * near) as i32;
            Area::around(whole(middle), side)
        });
        let bubble = self.bubble.bind().area().filter(|_| stays);
        let area = match (around, bubble) {
            (Some(around), Some(bubble)) => Some(around.joined_with(bubble)),
            (around, bubble) => around.or(bubble),
        };
        if area != self.noticed_in {
            self.noticed_in = area;
            self.pointer.watch(area);
        }
        let mut place = self.pointer.place();
        if let (Some(at), Some(bubble)) = (place, bubble)
            && bubble.closest(at) == at
        {
            self.bubble.bind_mut().hold();
            place = None;
        }
        let place = place.filter(|_| looks);
        self.noticed = self.attention.after(place, middle, self.size, near, delta);
    }
}
