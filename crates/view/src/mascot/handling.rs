//! The mouse on a mascot: carrying, turning and resizing it.

use std::time::{Duration, Instant};

use godot::classes::{DisplayServer, InputEventMouseButton};
use godot::global::{MouseButton, MouseButtonMask};
use godot::prelude::*;

use super::carrier::Course;
use super::zoom::Step;
use super::{MascotWindow, placement};
use crate::motion::{Turn, eased};

/// How fast Riggy grows and shrinks to a new size.
const ZOOM_RATE: f32 = 12.0;
/// How long the wheel has to rest until the window gets the new size.
const WHEEL_RESTS: Duration = Duration::from_millis(250);

impl MascotWindow {
    /// The user moves, turns or resizes Riggy, or has just done so.
    pub(super) fn is_handled(&self) -> bool {
        self.changed.is_some()
            || self.turning.is_some()
            || self.carrier.flies()
            || self.exit.is_some()
    }

    /// Lets Riggy grow or shrink to the size the user wants, and gives the windows what they need for it.
    pub(super) fn change_size(&mut self, delta: f32) {
        if self.settings.is_none() {
            return;
        }
        let goal = self.place.size as f32;
        if !self.windows.rest() {
            if self.windows.are_free() {
                // The hand is quicker than the animation.
                self.size = if self.hurries {
                    goal
                } else {
                    eased(self.size, goal, ZOOM_RATE, delta)
                };
            }
            let rests = self.changed.is_none_or(|time| time.elapsed() > WHEEL_RESTS);
            let settled = (rests || self.hurries) && (self.size - goal).abs() < 0.5;
            if settled {
                self.size = goal;
            }
            let seen = self.figure.is_visible();
            match self.windows.go_on_resizing(settled, goal as i32, seen) {
                Some(Step::PlaceUsual) => self.outline.forget(),
                Some(Step::ParkLarge) => self.hurries = false,
                Some(Step::PlaceLarge) | None => {}
            }
        }
        if self.windows.fit_cameras(self.size) {
            self.take_clicks();
        }
    }

    pub(super) fn press(&mut self, event: &Gd<InputEventMouseButton>) {
        if self.exit.is_some() {
            return;
        }
        let pressed = event.is_pressed();
        let point = self.windows.point_from_middle(event);
        match event.get_button_index() {
            MouseButton::LEFT if pressed => {
                self.hurries = !self.windows.rest();
                self.hold(point);
            }
            MouseButton::RIGHT if pressed => self.turning = Some(self.middle() + point),
            MouseButton::WHEEL_UP if pressed => self.resize(1.0),
            MouseButton::WHEEL_DOWN if pressed => self.resize(-1.0),
            _ => {}
        }
    }

    /// Riggy follows the mouse until the user lets go.
    pub(super) fn hold(&mut self, point: Vector2) {
        let middle = self.middle();
        self.carrier
            .change_or_start(middle, |flight| flight.hold(point));
        self.by_hand = true;
    }

    /// The middle of Riggy on the screens.
    pub(super) fn middle(&self) -> Vector2 {
        let (x, y) = if self.windows.rest() {
            self.middle_of_window()
        } else {
            self.windows.anchor()
        };
        Vector2::new(x as f32, y as f32)
    }

    /// Tells the window how to fly after the mouse. While the size changes, Riggy waits where it is.
    pub(super) fn fly(&mut self) {
        let (Some(flight), Some(mascot)) = (self.carrier.flight(), &self.settings) else {
            return;
        };
        if flight.has_arrived() {
            self.carrier.land();
            self.outline.forget();
            return;
        }
        if self.by_hand && flight.speed() != Vector2::ZERO {
            self.changed = Some(Instant::now());
        }
        let course = Course {
            mouse: mouse(),
            pressed: is_pressed(MouseButtonMask::LEFT),
            rate: 4.0 / mascot.flight_time,
            window: self.windows.to_carry(),
        };
        self.carrier.steer(self.windows.rest().then_some(course));
    }

    /// Turns Riggy with the mouse. What Godot tells about the way of the mouse is not used: it depends on the window the mouse is over, and on where it was seen last.
    pub(super) fn turn(&mut self) {
        let Some(before) = self.turning else {
            return;
        };
        let pressed = is_pressed(MouseButtonMask::RIGHT);
        let now = mouse();
        self.turning = pressed.then_some(now);
        let pixels = now - before;
        if pixels != Vector2::ZERO && self.settings.is_some() {
            let turn = Turn::of(&self.place).by(pixels);
            (self.place.turn, self.place.tilt) = (turn.side, turn.tilt);
            self.figure.set_basis(turn.basis());
            self.changed = Some(Instant::now());
        }
    }

    /// Changes the size around the middle of the window.
    fn resize(&mut self, notches: f32) {
        if !self.windows.can_resize() {
            return;
        }
        let largest = DisplayServer::singleton().screen_get_size();
        let largest = largest.x.min(largest.y);
        if self.settings.is_none() {
            return;
        }
        self.place.size = placement::resized(self.place.size, notches, largest.unsigned_abs());
        self.changed = Some(Instant::now());
        let middle = self.middle_of_window();
        self.windows.begin_resizing(middle, largest);
    }

    /// Lets only Riggy itself take clicks, not the empty parts of the window.
    pub(super) fn adapt_outline(&mut self) {
        let picture = self.base().get_viewport().and_then(|v| v.get_texture());
        if let Some(picture) = picture.and_then(|texture| texture.get_image()) {
            self.outline.take(picture, self.size);
            self.take_clicks();
        }
    }

    /// Lets the windows take clicks where the outline lies now.
    fn take_clicks(&mut self) {
        let outline = self.outline.points();
        if !self.click_through && !outline.is_empty() {
            self.windows.take_clicks(outline, self.size);
        }
    }
}

/// Where the mouse is on the screens.
fn mouse() -> Vector2 {
    let place = DisplayServer::singleton().mouse_get_position();
    Vector2::new(place.x as f32, place.y as f32)
}

/// Whether the button is pressed at this moment, even if nobody has told Godot that it was released.
fn is_pressed(button: MouseButtonMask) -> bool {
    let pressed = DisplayServer::singleton().mouse_get_button_state();
    pressed.is_set(button)
}

/// The closest pixel.
pub(super) fn whole(point: Vector2) -> (i32, i32) {
    (point.x.round() as i32, point.y.round() as i32)
}
