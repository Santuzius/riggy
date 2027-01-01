//! The agents with a Riggy of their own.

use serde::{Deserialize, Serialize};

use crate::messages::McpServer;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentProgram {
    ClaudeCode,
    Codex,
    #[serde(rename = "opencode")]
    OpenCode,
    Antigravity,
}

impl AgentProgram {
    pub const ALL: [Self; 4] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::OpenCode,
        Self::Antigravity,
    ];

    /// As the user knows it.
    pub fn name(self) -> &'static str {
        match self {
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::OpenCode => "OpenCode",
            Self::Antigravity => "Antigravity",
        }
    }

    /// Recognises the name from an agent's MCP connection.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|program| program.name().eq_ignore_ascii_case(name))
    }

    /// The Riggy that speaks for this name, including the first for other agents.
    pub fn for_name(name: &str) -> Self {
        Self::named(name).unwrap_or(Self::ClaudeCode)
    }

    /// Whether it uses the first Riggy, which also stands for all agents without one of their own, and comes when the user wants to see Riggy without an agent.
    pub fn is_first(self) -> bool {
        self == Self::ClaudeCode
    }

    /// The program with a further Riggy that has this name.
    pub fn further(name: &str) -> Option<Self> {
        Self::named(name).filter(|program| !program.is_first())
    }

    /// The command of its own that enters an MCP server for all projects of the user, without the server.
    pub fn enters(self) -> Option<&'static [&'static str]> {
        match self {
            Self::ClaudeCode => Some(&["claude", "mcp", "add", "--scope", "user"]),
            Self::Codex => Some(&["codex", "mcp", "add"]),
            Self::OpenCode => None,
            Self::Antigravity => Some(&["agy", "mcp", "add"]),
        }
    }

    /// The command that tells it about a server, which it then starts with `start`; none if it has no command for this.
    pub fn entering(self, server: McpServer, start: &[String]) -> Option<Vec<String>> {
        let words = self.enters()?.iter().copied();
        let words = words.chain([server.name(), "--"]).map(str::to_owned);
        Some(words.chain(start.iter().cloned()).collect())
    }
}

/// The word after which `riggy` holds Codex at the end of a turn until a task comes.
pub const HOLD_CODEX: &str = "hold-codex";

/// What became of an entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Entered {
    Added,
    /// The agent had one with this name and keeps it.
    WasThere,
}
