//! How Riggies come, go, fall asleep and wake up.

use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::{Settings, View};

use super::Riggy;
use crate::sessions::Sessions;
use crate::sleep::Sleep;

/// How long Riggy stays after a farewell, so that the user can read the agent's last words.
const FAREWELL: Duration = Duration::from_secs(10);

impl Riggy {
    /// Puts just this Riggy away, or brings it back with a click.
    pub fn toggle_sleep(&self, agent: AgentProgram) {
        self.update(true, true, |settings, sleep, sessions| {
            let has_voice = settings.speech.have_voice(&self.server.state());
            let wants_view = settings.view.shown_for(agent) != View::Off;
            let is_there = sessions.existing().contains(&agent);
            if is_there && !sleep.is_asleep(agent) && (has_voice || wants_view) {
                sessions.put_away(agent);
                sleep.fall_asleep(agent);
                self.speech.silence(agent);
            } else {
                sleep.wake(agent);
                if let Some(other) = sessions.stand_in(&settings.agents) {
                    sleep.wake(other);
                }
                if !has_voice && !wants_view {
                    // With both switched off a click would do nothing.
                    settings.view.show_for(agent, View::Mascot);
                }
            }
        });
    }

    pub fn is_asleep(&self, agent: AgentProgram) -> bool {
        self.sleep.lock().unwrap().is_asleep(agent)
    }

    /// Whether nothing is spoken for anyone.
    pub fn all_asleep(&self) -> bool {
        let sleep = self.sleep.lock().unwrap();
        sleep.all_asleep(&self.sessions.lock().unwrap().existing())
    }

    pub fn existing(&self) -> Vec<AgentProgram> {
        self.sessions.lock().unwrap().existing()
    }

    /// Goes if the user has said goodbye and nobody needs Riggy any more.
    pub fn take_leave(&self) {
        if self.sleep.lock().unwrap().is_leaving() {
            self.update(false, false, |_, sleep, sessions| {
                if sleep.is_leaving() && self.speech.is_silent() && sessions.are_quiet(FAREWELL) {
                    sleep.sleep_all();
                    sessions.put_away_calls();
                }
            });
        }
    }

    /// Prepares just the named Riggy to appear.
    fn call(
        &self,
        settings: &mut Settings,
        sleep: &mut Sleep,
        sessions: &mut Sessions,
        agent: AgentProgram,
    ) {
        sessions.call(agent);
        sleep.wake(agent);
        settings.view.show_for(agent, View::Mascot);
    }

    pub fn appear(&self, agent: AgentProgram) {
        self.update(true, true, |settings, sleep, sessions| {
            self.call(settings, sleep, sessions, agent);
        });
    }

    pub fn try_as(&self, agent: AgentProgram, state: Option<AgentState>) {
        self.update(true, true, |settings, sleep, sessions| {
            self.call(settings, sleep, sessions, agent);
            sessions.try_as(agent, state);
        });
    }
}
