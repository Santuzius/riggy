//! How a mascot comes, goes and flies home.

use godot::prelude::*;

use super::flight::Flight;
use super::handling::whole;
use super::passage::Exit;
use super::{MascotWindow, placement};
use crate::avatar::Travel;

/// How far Riggy flies in one `flight_time` when it comes or leaves, in its own sizes.
const FLYING: f32 = 4.0;

impl MascotWindow {
    /// Leaves the desktop through its closest side. Afterwards nothing is shown any more, unless Riggy is wanted again before that.
    pub(crate) fn leave(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let place = match self.carrier.flight() {
            Some(flight) if self.by_hand => flight.goal(),
            _ => self.middle(),
        };
        let screens = &self.surroundings.screens;
        if self.changed.take().is_some() && self.settings.is_some() {
            placement::remember(&mut self.place, whole(place), screens);
            self.farewell = Some(self.place.clone());
        }
        let size = self.place.size as i32;
        let from = self.middle();
        let exit = if self.figure.is_visible() && self.windows.exist() {
            Exit::from(whole(from), size, screens)
        } else {
            Exit::AtOnce
        };
        self.entrance = None;
        self.turning = None;
        self.by_hand = false;
        self.hurries = !self.windows.rest();
        // Until it has turned to the side, Riggy ends what it was doing.
        self.carrier.change(Flight::release);
        self.exit = Some(exit);
    }

    pub(crate) fn is_gone(&self) -> bool {
        let flight = || self.carrier.flight().map(|flight| flight.middle());
        let middle = || flight().unwrap_or_else(|| self.middle());
        self.exit.is_some_and(|exit| exit.is_passed(middle().x))
    }

    /// How Riggy crosses the screen: it hovers unless it comes or leaves.
    pub(crate) fn travel(&self) -> Travel {
        let flight = self.carrier.flight();
        let speed = match flight {
            Some(flight) if self.windows.rest() => {
                flight.speed() * Vector2::new(1.0, -1.0) / self.size
            }
            _ => Vector2::ZERO,
        };
        let flies_to_the_right = match (self.exit, self.entrance, flight) {
            (Some(Exit::Through { to_the_right, .. }), ..) => Some(to_the_right),
            (_, Some(entrance), _) => Some(entrance.to_the_right),
            (.., Some(flight)) => flight.arrives_to_the_right(),
            _ => None,
        };
        match flies_to_the_right {
            Some(to_the_right) => Travel::Flying {
                speed,
                to_the_right,
                leaves: self.exit.is_some(),
            },
            None => Travel::Hovering(speed),
        }
    }

    /// Riggy looks to where it comes or leaves, so it flies there now.
    pub(crate) fn set_off(&mut self) {
        let Some(mascot) = &self.settings else {
            return;
        };
        let speed = FLYING * self.size / mascot.flight_time;
        let middle = self.middle();
        if let (Some(entrance), Some(home)) = (self.entrance, self.home())
            && entrance.is_reached(self.middle_of_window())
        {
            self.entrance = None;
            self.by_hand = false;
            self.figure.set_visible(true);
            self.carrier.start(Flight::arriving(middle, home, speed));
        }
        let Some(Exit::Through { to_the_right, .. }) = self.exit else {
            return;
        };
        let speed = if to_the_right { speed } else { -speed };
        self.carrier
            .change_or_start(middle, |flight| flight.leave(speed));
    }
}

impl MascotWindow {
    /// Keeps Riggy at the side of the desktop until it flies in.
    pub(super) fn enter(&mut self) {
        let Some(mut entrance) = self.entrance.take() else {
            return;
        };
        if !self.windows.have_places() {
            self.figure.set_visible(true);
            return;
        }
        if !entrance.is_reached(self.middle_of_window()) {
            self.windows.shift(entrance.outside);
        }
        entrance.wait();
        self.entrance = Some(entrance);
    }

    /// The place the settings name.
    fn home(&self) -> Option<Vector2> {
        let (x, y) = self.home_pixel()?;
        Some(Vector2::new(x as f32, y as f32))
    }

    pub(super) fn home_pixel(&self) -> Option<(i32, i32)> {
        self.settings.as_ref()?;
        let screens = &self.surroundings.screens;
        placement::beside(&self.place, &self.beside, screens)
    }

    /// Flies to the place the settings name.
    pub(super) fn fly_home(&mut self) {
        if let (Some(home), true) = (self.home(), self.carrier.flies()) {
            self.by_hand = false;
            self.carrier.change(|flight| flight.head_for(home));
        }
    }

    pub(super) fn middle_of_window(&self) -> (i32, i32) {
        // The window lags behind a flight.
        let flight = self.carrier.flight();
        let flight = flight.map(|flight| whole(flight.middle()));
        flight.unwrap_or_else(|| self.windows.middle())
    }
}
