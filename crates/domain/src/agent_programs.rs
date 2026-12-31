//! Agents that have a command of their own to enter an MCP server.

use serde::{Deserialize, Serialize};

use crate::messages::McpServer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentProgram {
    ClaudeCode,
    Codex,
}

impl AgentProgram {
    pub const ALL: [Self; 2] = [Self::ClaudeCode, Self::Codex];

    /// As the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
        }
    }

    /// Recognises the name from an agent's MCP connection.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|program| program.name().eq_ignore_ascii_case(name))
    }

    /// What the user writes in a terminal to start it.
    pub fn program(self) -> &'static str {
        match self {
            Self::ClaudeCode => "claude",
            Self::Codex => "codex",
        }
    }

    /// The file with the user's rules for all projects, which it reads at the start of every conversation.
    pub fn rules(self) -> &'static str {
        match self {
            Self::ClaudeCode => "~/.claude/CLAUDE.md",
            Self::Codex => "~/.codex/AGENTS.md",
        }
    }

    /// The command that tells it about a server, which it then starts with `start`. It counts for all projects of the user.
    pub fn entering(self, server: McpServer, start: &[String]) -> Vec<String> {
        let add = match self {
            Self::ClaudeCode => &["mcp", "add", "--scope", "user"][..],
            Self::Codex => &["mcp", "add"],
        };
        std::iter::once(self.program())
            .chain(add.iter().copied())
            .chain([server.name(), "--"])
            .map(str::to_owned)
            .chain(start.iter().cloned())
            .collect()
    }
}

/// What became of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entered {
    Added,
    /// The agent had one with this name and keeps it.
    WasThere,
}
