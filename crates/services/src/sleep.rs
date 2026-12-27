//! Whether Riggy is awake. It comes with the user's greeting and goes with their farewell, or with a click; its settings only say what it does while it is awake.

use riggy_domain::agent::{AgentState, Visit};
use riggy_domain::settings::{Settings, StartSettings, View};

#[derive(Debug, Default)]
pub struct Sleep {
    asleep: bool,
    /// The user has said goodbye, and Riggy goes as soon as nobody needs it any more.
    leaving: bool,
}

impl Sleep {
    /// Asleep, if something else than a click can wake Riggy.
    pub fn from_the_start(start: &StartSettings) -> Self {
        Self {
            asleep: start.with_greeting || start.with_agent,
            leaving: false,
        }
    }

    pub fn is_deep(&self) -> bool {
        self.asleep
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving
    }

    pub fn wake(&mut self) {
        *self = Self::default();
    }

    pub fn fall_asleep(&mut self) {
        *self = Self {
            asleep: true,
            leaving: false,
        };
    }

    /// Takes note of what an agent says. `is_new` means that it was not at work before, so the user has just written to it.
    pub fn hear(
        &mut self,
        start: &StartSettings,
        state: AgentState,
        visit: Option<Visit>,
        is_new: bool,
    ) {
        match visit.filter(|_| start.with_greeting) {
            Some(Visit::Arrives) => self.wake(),
            Some(Visit::Leaves) => self.leaving = !self.asleep,
            None => {
                if is_new && state == AgentState::Working {
                    self.leaving = false;
                }
                // What is only finished can wait until the user is back.
                if start.with_agent && state != AgentState::Done {
                    self.asleep = false;
                }
            }
        }
    }

    /// The settings as they count now.
    pub fn in_effect(&self, settings: &Settings) -> Settings {
        let mut settings = settings.clone();
        if self.asleep {
            settings.speech.on = false;
            settings.view.shown = View::Off;
        }
        settings
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DONE: AgentState = AgentState::Done;
    const WORKING: AgentState = AgentState::Working;

    fn start(with_greeting: bool, with_agent: bool) -> StartSettings {
        StartSettings {
            with_greeting,
            with_agent,
            ..StartSettings::default()
        }
    }

    #[test]
    fn a_greeting_wakes_riggy() {
        let start = start(true, false);
        let mut sleep = Sleep::from_the_start(&start);
        sleep.hear(&start, WORKING, None, true);
        assert!(sleep.is_deep());
        sleep.hear(&start, WORKING, Some(Visit::Arrives), true);
        assert!(!sleep.is_deep());
    }

    #[test]
    fn the_first_agent_wakes_riggy_unless_it_has_only_finished() {
        let start = start(false, true);
        let mut sleep = Sleep::from_the_start(&start);
        sleep.hear(&start, DONE, None, true);
        assert!(sleep.is_deep());
        sleep.hear(&start, WORKING, None, true);
        assert!(!sleep.is_deep());
    }

    #[test]
    fn a_farewell_holds_until_the_user_writes_again() {
        let start = start(true, true);
        let mut sleep = Sleep::default();
        sleep.hear(&start, DONE, Some(Visit::Leaves), false);
        assert!(sleep.is_leaving() && !sleep.is_deep());
        // Another agent goes on with its work.
        sleep.hear(&start, WORKING, None, false);
        assert!(sleep.is_leaving());
        sleep.hear(&start, WORKING, None, true);
        assert!(!sleep.is_leaving());
        sleep.fall_asleep();
        sleep.hear(&start, DONE, Some(Visit::Leaves), true);
        assert!(sleep.is_deep() && !sleep.is_leaving());
    }

    #[test]
    fn without_the_switch_words_change_nothing() {
        let start = start(false, false);
        assert!(!Sleep::from_the_start(&start).is_deep());
        let mut sleep = Sleep::default();
        sleep.hear(&start, DONE, Some(Visit::Leaves), true);
        assert!(!sleep.is_leaving());
    }
}
