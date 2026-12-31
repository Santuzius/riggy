//! Which Riggies can be seen and heard with the current settings and sessions.

use riggy_domain::agent::AgentSession;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::monitors::Content;
use riggy_domain::settings::{Settings, Stage, View};

use crate::sessions::Sessions;
use crate::sleep::Sleep;

pub struct Presence {
    pub asleep: bool,
    pub sleeping: Vec<AgentProgram>,
    pub figures: Vec<AgentProgram>,
    pub stage: Option<Stage>,
}

impl Presence {
    pub fn of(settings: &Settings, sleep: &Sleep, sessions: &Sessions) -> Self {
        let existing = sessions.existing();
        let sleeping: Vec<_> = existing
            .iter()
            .copied()
            .filter(|&program| sleep.is_asleep(program))
            .collect();
        let asleep = sleeping.len() == existing.len();
        let second = existing.iter().copied().find(|program| !program.is_first());
        let figures: Vec<_> = existing
            .into_iter()
            .filter(|&program| {
                if sleep.is_asleep(program) || !sessions.displays(program) {
                    return false;
                }
                match settings.view.shown_for(program) {
                    View::Off => false,
                    View::Mascot => true,
                    View::Window => program.is_first() || Some(program) == second,
                }
            })
            .collect();
        let stage = settings.view.stage().filter(|_| !figures.is_empty());
        Self {
            asleep,
            sleeping,
            figures,
            stage,
        }
    }

    /// The common settings as they count for the processes while any Riggy is awake.
    pub fn in_effect(&self, settings: &Settings) -> Settings {
        let mut settings = settings.clone();
        settings.speech.on &= !self.asleep;
        if self.stage.is_none() {
            settings.view.shown = View::Off;
        }
        settings
    }

    pub fn shows(&self, settings: &Settings, monitors: &[Content], session: &AgentSession) -> bool {
        if self.stage.is_none() {
            return false;
        }
        if settings.view.shown.is_room() {
            return monitors.iter().any(
                |content| matches!(content, Content::Session(shown) if shown.id == session.id),
            );
        }
        self.figures
            .contains(&AgentProgram::for_name(&session.name))
    }
}
