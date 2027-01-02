//! Which Riggies can be seen and heard with the current settings and sessions.

use riggy_domain::agent::AgentSession;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::settings::{GraphicsCard, Settings, View};

use crate::sessions::Sessions;
use crate::sleep::Sleep;

pub struct Presence {
    pub asleep: bool,
    pub sleeping: Vec<AgentProgram>,
    pub figures: Vec<AgentProgram>,
    pub card: Option<GraphicsCard>,
}

impl Presence {
    pub fn of(settings: &Settings, sleep: &Sleep, sessions: &Sessions) -> Self {
        let existing = sessions.existing();
        let sleeping: Vec<_> = existing
            .iter()
            .copied()
            .filter(|&program| sleep.is_asleep(program))
            .collect();
        let asleep = sleep.all_asleep(&existing);
        let mut figures = sessions.greeting();
        if figures.is_empty() {
            figures = existing;
            figures.retain(|&program| {
                !sleep.is_asleep(program)
                    && sessions.displays(program)
                    && settings.view.shown_for(program) == View::Mascot
            });
        }
        let card = (!figures.is_empty()).then_some(settings.view.mascot.card);
        Self {
            asleep,
            sleeping,
            figures,
            card,
        }
    }

    /// The common settings as they count for the processes while any Riggy is awake.
    pub fn in_effect(&self, settings: &Settings) -> Settings {
        let mut settings = settings.clone();
        settings.speech.on &= !self.asleep;
        if self.card.is_none() {
            settings.view.shown = View::Off;
        }
        settings
    }

    pub fn shows(&self, session: &AgentSession) -> bool {
        self.figures
            .contains(&AgentProgram::for_name(&session.name))
    }
}
