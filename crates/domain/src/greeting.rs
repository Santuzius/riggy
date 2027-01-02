//! How the Riggies introduce themselves in the setup. They only show it in their bubbles, since there is no voice yet.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agent::AgentState;
use crate::agent_programs::AgentProgram;
use crate::settings::MascotPlace;

/// Where each of them stands meanwhile, and how large it is.
pub type Scene = BTreeMap<AgentProgram, MascotPlace>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Greeting {
    /// The user is asked whether they want to see them.
    Hello,
    /// The user has said yes.
    Welcome,
}

impl Greeting {
    /// What the Riggy of this agent says.
    pub const fn text(self, agent: AgentProgram) -> &'static str {
        match (self, agent) {
            (Self::Hello, AgentProgram::ClaudeCode) => "Hi! I'm the Riggy of Claude Code.",
            (Self::Hello, AgentProgram::Codex) => "Hello from Codex! May I stay?",
            (Self::Hello, AgentProgram::OpenCode) => "Hey, OpenCode here. Nice desktop!",
            (Self::Hello, AgentProgram::Antigravity) => "Greetings! Antigravity keeps me floating.",
            (Self::Welcome, AgentProgram::ClaudeCode) => "Welcome to the Riggy Collective!",
            (Self::Welcome, AgentProgram::Codex) => "Nice!",
            (Self::Welcome, AgentProgram::OpenCode) => "I look forward to working together!",
            (Self::Welcome, AgentProgram::Antigravity) => "Great, let's get started!",
        }
    }

    /// What it shows meanwhile.
    pub const fn state(self) -> AgentState {
        match self {
            Self::Hello => AgentState::Question,
            Self::Welcome => AgentState::Done,
        }
    }
}
