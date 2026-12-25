//! The agents Riggy works for and what they are doing.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::language::Language;

/// What an agent says it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// It works and needs nothing.
    Working,
    /// It waits for an answer of the user.
    Question,
    /// It waits for the user to approve a plan.
    Plan,
    /// It has finished.
    Done,
}

impl AgentState {
    pub const ALL: [Self; 4] = [Self::Working, Self::Question, Self::Plan, Self::Done];

    pub fn name(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Question => "question",
            Self::Plan => "plan",
            Self::Done => "done",
        }
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for AgentState {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|state| state.name() == name)
            .ok_or_else(|| format!("unknown state {name:?}"))
    }
}

/// Tells the agents apart that are connected at the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentId(pub u64);

impl AgentId {
    /// Belongs to no agent; theirs start at 1.
    pub const NOBODY: Self = Self(0);
}

/// An agent from its first message until its connection ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSession {
    pub id: AgentId,
    /// The name of the agent's program, such as "Claude Code".
    pub name: String,
    pub state: AgentState,
    /// Its latest message.
    pub text: String,
}

/// What an agent tells the user, and what it is doing meanwhile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    pub text: String,
    pub language: Language,
    pub state: AgentState,
}
