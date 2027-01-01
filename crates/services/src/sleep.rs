//! Whether Riggy is awake. It comes with the user's greeting and goes with their farewell, or with a click; its settings only say what it does while it is awake.

use std::collections::BTreeMap;

use riggy_domain::agent::{AgentState, Visit};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::StartSettings;

#[derive(Debug, Default)]
pub struct Sleep {
    /// Also applies to programs that have yet to connect.
    default_asleep: bool,
    choices: BTreeMap<AgentProgram, bool>,
    /// The user has said goodbye, and every Riggy goes when nobody needs it any more.
    leaving: bool,
}

impl Sleep {
    pub fn is_asleep(&self, agent: AgentProgram) -> bool {
        self.choices
            .get(&agent)
            .copied()
            .unwrap_or(self.default_asleep)
    }

    /// Without any Riggy, those that were there last count, so that the voice stays ready for the next one.
    pub fn all_asleep(&self, existing: &[AgentProgram]) -> bool {
        if existing.is_empty() {
            return if self.choices.is_empty() {
                self.default_asleep
            } else {
                self.choices.values().all(|&is_asleep| is_asleep)
            };
        }
        existing.iter().all(|&agent| self.is_asleep(agent))
    }

    pub fn is_leaving(&self) -> bool {
        self.leaving
    }

    pub fn wake(&mut self, agent: AgentProgram) {
        self.choices.insert(agent, false);
        self.leaving = false;
    }

    pub fn wake_all(&mut self) {
        *self = Self::default();
    }

    pub fn fall_asleep(&mut self, agent: AgentProgram) {
        self.choices.insert(agent, true);
    }

    pub fn sleep_all(&mut self) {
        *self = Self {
            default_asleep: true,
            ..Self::default()
        };
    }

    /// Takes note of what an agent says. `is_new` means that it was not at work before, so the user has just written to it.
    pub fn hear(
        &mut self,
        agent: AgentProgram,
        start: &StartSettings,
        state: AgentState,
        visit: Option<Visit>,
        is_new: bool,
    ) {
        match visit.filter(|_| start.with_greeting) {
            Some(Visit::Arrives) => self.wake(agent),
            Some(Visit::Leaves) => self.leaving = true,
            None => {
                if is_new && state == AgentState::Working {
                    self.leaving = false;
                }
                // What is only finished can wait until the user is back.
                if start.with_agent && state != AgentState::Done {
                    self.choices.insert(agent, false);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIRST: AgentProgram = AgentProgram::ClaudeCode;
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
        let mut sleep = Sleep::default();
        sleep.sleep_all();
        sleep.hear(FIRST, &start, WORKING, None, true);
        assert!(sleep.is_asleep(FIRST));
        sleep.hear(FIRST, &start, WORKING, Some(Visit::Arrives), true);
        assert!(!sleep.is_asleep(FIRST));
    }

    #[test]
    fn the_first_agent_wakes_riggy_unless_it_has_only_finished() {
        let start = start(false, true);
        let mut sleep = Sleep::default();
        sleep.sleep_all();
        sleep.hear(FIRST, &start, DONE, None, true);
        assert!(sleep.is_asleep(FIRST));
        sleep.hear(FIRST, &start, WORKING, None, true);
        assert!(!sleep.is_asleep(FIRST));
    }

    #[test]
    fn a_farewell_holds_until_the_user_writes_again() {
        let start = start(true, true);
        let mut sleep = Sleep::default();
        sleep.hear(FIRST, &start, DONE, Some(Visit::Leaves), false);
        assert!(sleep.is_leaving() && !sleep.is_asleep(FIRST));
        // Another agent goes on with its work.
        sleep.hear(FIRST, &start, WORKING, None, false);
        assert!(sleep.is_leaving());
        sleep.hear(FIRST, &start, WORKING, None, true);
        assert!(!sleep.is_leaving());
        sleep.fall_asleep(FIRST);
        sleep.hear(FIRST, &start, DONE, Some(Visit::Leaves), true);
        assert!(sleep.is_asleep(FIRST) && sleep.is_leaving());
        sleep.sleep_all();
        assert!(!sleep.is_leaving());
    }

    #[test]
    fn without_the_switch_words_change_nothing() {
        let start = start(false, false);
        assert!(!Sleep::default().is_asleep(FIRST));
        let mut sleep = Sleep::default();
        sleep.hear(FIRST, &start, DONE, Some(Visit::Leaves), true);
        assert!(!sleep.is_leaving());
    }
}
