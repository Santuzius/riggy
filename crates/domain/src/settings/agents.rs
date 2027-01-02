//! What Riggy tells the agents, and who works for whom.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::thinking;
use crate::agent_programs::AgentProgram;
use crate::roles::Role;

/// Which agents there are, and what Riggy tells them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AgentSettings {
    /// Those the user works with. One that speaks is added by itself.
    pub used: BTreeSet<AgentProgram>,
    /// When and how to speak; off for users who write their own instructions.
    pub instructions: bool,
    /// To speak the messages between the first and the final one as well.
    pub speak_while_working: bool,
    /// To name another thinking level when the kind of work changes.
    #[serde(alias = "suggest_thinking", deserialize_with = "thinking")]
    pub thinking: Suggestions,
    /// To say when a good moment has come to compact the context.
    pub compacting: Suggestions,
    /// The agent that may hand tasks to the others.
    pub employer: AgentProgram,
    /// Whether the employer waits while an employee works, so that the user can follow.
    pub linear: bool,
}

impl AgentSettings {
    /// Whether there are two agents that could work together.
    pub fn are_several(&self) -> bool {
        self.used.len() > 1
    }

    /// Takes the agent in, or leaves it out. Work is handed out by one of those that are there.
    pub fn use_agent(&mut self, agent: AgentProgram, on: bool) {
        if on {
            self.used.insert(agent);
        } else {
            self.used.remove(&agent);
        }
        if !self.used.contains(&self.employer)
            && let Some(&first) = self.used.first()
        {
            self.employer = first;
        }
    }

    /// The role of the agent with this name.
    pub fn role(&self, agent: &str) -> Role {
        if AgentProgram::named(agent) == Some(self.employer) {
            Role::Employer
        } else {
            Role::Employee
        }
    }
}

impl Default for AgentSettings {
    fn default() -> Self {
        Self {
            used: AgentProgram::ALL.into(),
            instructions: true,
            speak_while_working: true,
            thinking: Suggestions::Suggest,
            compacting: Suggestions::Suggest,
            employer: AgentProgram::ClaudeCode,
            linear: true,
        }
    }
}

/// Whether an agent suggests something to the user by itself, and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Suggestions {
    Off,
    /// It tells the user in its message.
    Suggest,
    /// Riggy says it too.
    SuggestAloud,
}
