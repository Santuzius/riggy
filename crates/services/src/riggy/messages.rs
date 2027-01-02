//! The chat of the agents, as the windows get it.

use riggy_domain::agent::{AgentState, Caller};
use riggy_domain::history::{Entry, Keeping, Told};
use riggy_domain::language::Language;
use riggy_domain::messages::Event;

use super::Riggy;

impl Riggy {
    pub(super) fn remember(
        &self,
        agent: &Caller,
        text: String,
        language: Language,
        state: AgentState,
    ) {
        let what = Told::Said {
            text,
            language,
            state,
        };
        self.add_to_history(agent, what);
    }

    pub(super) fn add_to_history(&self, agent: &Caller, what: Told) {
        let mut history = self.history.lock().unwrap();
        let (entry, saved) = history.add(&agent.name, what);
        self.audience.tell(&Event::Told(entry));
        if let Err(err) = saved {
            // The user would see this with every message.
            eprintln!("riggy: {err}");
        }
    }

    pub(super) fn keep_messages(&self, keep: Keeping) {
        let mut history = self.history.lock().unwrap();
        let kept = history.keep(keep);
        self.tell_oldest(history.entries());
        if let Err(err) = kept {
            self.complain(err);
        }
    }

    /// Lets go of messages that are older than the user wants.
    pub fn forget_old_messages(&self) {
        let mut history = self.history.lock().unwrap();
        match history.forget_old() {
            Ok(true) => self.tell_oldest(history.entries()),
            Ok(false) => {}
            Err(err) => {
                eprintln!("riggy: {err}");
                self.tell_oldest(history.entries());
            }
        }
    }

    fn tell_oldest(&self, entries: &[Entry]) {
        let oldest = entries.first().map(|entry| entry.number);
        self.audience.tell(&Event::Forgotten { oldest });
    }
}
