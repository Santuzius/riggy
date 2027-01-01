//! The view and the settings window: who gets to see what, and when they open.

use std::sync::atomic::Ordering;
use std::sync::mpsc::Receiver;
use std::time::Instant;

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::Event;
use riggy_domain::settings::{GraphicsCard, Settings, View};

use super::Riggy;
use crate::presence::Presence;
use crate::sessions::Sessions;

impl Riggy {
    /// The events for a new view, first those that describe the present state.
    pub fn view_joined(&self) -> Receiver<Event> {
        let settings = self.settings.lock().unwrap();
        let sleep = self.sleep.lock().unwrap();
        let mut sessions = self.sessions.lock().unwrap();
        let presence = Presence::of(&settings, &sleep, &sessions);
        self.views.fetch_add(1, Ordering::Relaxed);
        *self.last_card.lock().unwrap() = presence.card;
        sessions.appear(|session| presence.shows(session));
        self.joined(&settings, &sessions, presence)
    }

    /// The events for a window with the settings alone, which counts as no view.
    pub fn settings_joined(&self) -> Receiver<Event> {
        let settings = self.settings.lock().unwrap();
        let sleep = self.sleep.lock().unwrap();
        let sessions = self.sessions.lock().unwrap();
        let presence = Presence::of(&settings, &sleep, &sessions);
        self.joined(&settings, &sessions, presence)
    }

    /// The present state for a new view or settings window.
    fn joined(
        &self,
        settings: &Settings,
        sessions: &Sessions,
        presence: Presence,
    ) -> Receiver<Event> {
        self.audience.joined(vec![
            Event::Settings(Box::new(settings.clone())),
            Event::Asleep {
                all: presence.asleep,
                programs: presence.sleeping,
            },
            Event::Words(self.store.words(settings.speech.model)),
            Event::Offer(Box::new(self.offer.lock().unwrap().clone())),
            Event::Shown(sessions.programs()),
            Event::Figures(presence.figures),
        ])
    }

    /// A view has gone. The settings stay: it may have crashed, or the user logs out.
    pub fn view_left(&self) {
        self.views.fetch_sub(1, Ordering::Relaxed);
    }

    /// Whether this Riggy has a figure in the current view.
    pub fn seen(&self, agent: AgentProgram) -> bool {
        let settings = self.settings.lock().unwrap();
        let sleep = self.sleep.lock().unwrap();
        let sessions = self.sessions.lock().unwrap();
        let presence = Presence::of(&settings, &sleep, &sessions);
        presence.figures.contains(&agent) && self.is_in_sight(presence.card)
    }

    /// A departing view does not count while its replacement still starts.
    pub(super) fn is_in_sight(&self, card: Option<GraphicsCard>) -> bool {
        card.is_some()
            && self.views.load(Ordering::Relaxed) > 0
            && *self.last_card.lock().unwrap() == card
    }

    /// Shows or hides every mascot, also if the view has crashed meanwhile.
    pub fn show(&self, view: View) {
        self.update(true, true, |settings, sleep, sessions| {
            settings.view.show_all(view);
            if view != View::Off {
                sleep.wake_all();
                sessions.stand_in();
            }
        });
    }

    /// Shows or hides the mascot from its tray menu.
    pub fn show_for(&self, agent: AgentProgram, view: View) {
        self.update(true, view != View::Off, |settings, sleep, sessions| {
            settings.view.show_for(agent, view);
            if view != View::Off {
                sleep.wake(agent);
                sessions.stand_in();
            }
        });
    }

    pub(super) fn run_view(&self, card: Option<GraphicsCard>) {
        *self.view_asked.lock().unwrap() = card.map(|_| Instant::now());
        self.view.run(card);
    }

    /// Shows the settings window.
    pub fn open_settings(&self) {
        // A window that is open already comes to the front.
        self.audience.tell(&Event::OpenSettings);
        self.tell_words(self.settings().speech.model);
        self.view.open_settings();
    }
}
