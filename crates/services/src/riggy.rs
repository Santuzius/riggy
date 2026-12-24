//! The core: takes what the agents say and tells the views what to show.

use std::sync::Mutex;
use std::sync::mpsc::Receiver;

use riggy_domain::agent::{AgentId, Message};
use riggy_domain::messages::{Answer, Event};
use riggy_domain::ports::AgentEvents;

use crate::audience::Audience;
use crate::sessions::Sessions;

#[derive(Default)]
pub struct Riggy {
    sessions: Mutex<Sessions>,
    audience: Audience,
}

impl Riggy {
    /// The events for a new view, first those that describe the present state.
    pub fn events(&self) -> Receiver<Event> {
        let sessions = self.sessions.lock().unwrap();
        self.audience
            .joined(vec![Event::Shown(sessions.shown().cloned())])
    }

    /// Changes the sessions and tells the views if another one is shown now, or in another state.
    fn change_sessions(&self, change: impl FnOnce(&mut Sessions)) {
        let mut sessions = self.sessions.lock().unwrap();
        let before = sessions.shown().cloned();
        change(&mut sessions);
        let now = sessions.shown().cloned();
        if now != before {
            self.audience.tell(&Event::Shown(now));
        }
    }
}

impl AgentEvents for Riggy {
    fn spoke(&self, agent: AgentId, name: &str, message: Message) -> Answer {
        self.change_sessions(|sessions| sessions.spoke(agent, name, &message));
        Answer::Speaking
    }

    fn left(&self, agent: AgentId) {
        self.change_sessions(|sessions| sessions.left(agent));
    }
}
