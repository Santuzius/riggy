//! The connected agents. Riggy shows the one that spoke last.

use riggy_domain::agent::{AgentId, AgentSession, AgentState, Message};

#[derive(Default)]
pub struct Sessions {
    /// Ordered by their latest message, the newest last.
    agents: Vec<AgentSession>,
    trial: Option<Trial>,
}

/// What the user tries out. It hides the agents until one of them speaks.
enum Trial {
    Idle,
    State(AgentSession),
}

impl Sessions {
    /// Takes over an agent's message; its first one starts the session.
    pub fn spoke(&mut self, id: AgentId, name: &str, message: &Message) {
        self.left(id);
        self.trial = None;
        self.agents.push(AgentSession {
            id,
            name: name.into(),
            state: message.state,
            text: message.text.clone(),
        });
    }

    pub fn left(&mut self, id: AgentId) {
        self.agents.retain(|session| session.id != id);
    }

    /// Shows a state, or idleness, that comes from no agent.
    pub fn try_out(&mut self, state: Option<AgentState>) {
        self.trial = Some(state.map_or(Trial::Idle, |state| {
            Trial::State(AgentSession {
                id: AgentId::NOBODY,
                name: "riggy show".into(),
                state,
                text: String::new(),
            })
        }));
    }

    /// The session Riggy shows.
    pub fn shown(&self) -> Option<&AgentSession> {
        match &self.trial {
            Some(Trial::Idle) => None,
            Some(Trial::State(session)) => Some(session),
            None => self.agents.last(),
        }
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::language::Language;

    use super::*;

    fn message(state: AgentState) -> Message {
        Message {
            text: format!("I am at {state}"),
            language: Language::English,
            state,
        }
    }

    #[test]
    fn the_agent_that_spoke_last_is_shown() {
        let mut sessions = Sessions::default();
        assert_eq!(sessions.shown(), None);
        sessions.spoke(AgentId(1), "Claude Code", &message(AgentState::Working));
        sessions.spoke(AgentId(2), "Codex", &message(AgentState::Plan));
        assert_eq!(sessions.shown().unwrap().name, "Codex");
        sessions.spoke(AgentId(1), "Claude Code", &message(AgentState::Question));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Question);
        sessions.left(AgentId(1));
        assert_eq!(sessions.shown().unwrap().name, "Codex");
    }

    #[test]
    fn a_trial_lasts_until_an_agent_speaks() {
        let mut sessions = Sessions::default();
        sessions.spoke(AgentId(1), "Codex", &message(AgentState::Working));
        sessions.try_out(Some(AgentState::Plan));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Plan);
        sessions.try_out(None);
        assert_eq!(sessions.shown(), None);
        sessions.spoke(AgentId(1), "Codex", &message(AgentState::Done));
        assert_eq!(sessions.shown().unwrap().state, AgentState::Done);
    }
}
