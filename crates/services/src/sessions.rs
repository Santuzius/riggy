//! The connected agents. Riggy shows the one that spoke last.

use riggy_domain::agent::{AgentId, AgentSession, Message};

/// Ordered by their latest message, the newest last.
#[derive(Default)]
pub struct Sessions(Vec<AgentSession>);

impl Sessions {
    /// Takes over an agent's message; its first one starts the session.
    pub fn spoke(&mut self, id: AgentId, name: &str, message: &Message) {
        self.left(id);
        self.0.push(AgentSession {
            id,
            name: name.into(),
            state: message.state,
            text: message.text.clone(),
        });
    }

    pub fn left(&mut self, id: AgentId) {
        self.0.retain(|session| session.id != id);
    }

    /// The session Riggy shows.
    pub fn shown(&self) -> Option<&AgentSession> {
        self.0.last()
    }
}

#[cfg(test)]
mod tests {
    use riggy_domain::agent::AgentState;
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
}
