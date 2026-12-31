//! Everyone who watches Riggy.

use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use riggy_domain::messages::Event;

#[derive(Default)]
pub struct Audience(Mutex<Watching>);

#[derive(Default)]
struct Watching {
    watchers: Vec<Sender<Event>>,
    /// A view can open in the middle of a text.
    speaking: Option<Event>,
}

impl Audience {
    /// The events for a new watcher, first `present`, which describe the present state.
    pub fn joined(&self, present: Vec<Event>) -> Receiver<Event> {
        let (sender, receiver) = mpsc::channel();
        for event in present {
            let _ = sender.send(event);
        }
        let mut watching = self.0.lock().unwrap();
        if let Some(speaking) = &watching.speaking {
            let _ = sender.send(speaking.clone());
        }
        watching.watchers.push(sender);
        receiver
    }

    /// Tells everyone; whoever has left is forgotten.
    pub fn tell(&self, event: &Event) {
        let mut watching = self.0.lock().unwrap();
        if let Event::Speaking {
            program, spoken, ..
        } = event
        {
            watching.speaking = spoken.as_ref().map(|text| Event::Speaking {
                program: program.clone(),
                spoken: Some(text.clone()),
                already_playing: true,
            });
        }
        watching
            .watchers
            .retain(|watcher| watcher.send(event.clone()).is_ok());
    }
}
