//! Everyone who watches Riggy.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use riggy_domain::messages::Event;

#[derive(Default)]
pub struct Audience(Mutex<Vec<Sender<Event>>>);

impl Audience {
    /// The events for a new watcher, first `present`, which describe the present state.
    pub fn joined(&self, present: Vec<Event>) -> Receiver<Event> {
        let (sender, receiver) = mpsc::channel();
        for event in present {
            let _ = sender.send(event);
        }
        self.0.lock().unwrap().push(sender);
        receiver
    }

    /// Tells everyone; whoever has left is forgotten.
    pub fn tell(&self, event: &Event) {
        self.0
            .lock()
            .unwrap()
            .retain(|watcher| watcher.send(event.clone()).is_ok());
    }
}
