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

/// What tells one program from the others. Another one gets its entry in [`AgentProgram::traits`] and its colours in [`crate::look`].
struct Traits {
    /// As the user knows it.
    name: &'static str,
    /// As the settings name it.
    key: &'static str,
    enters: Option<&'static [&'static str]>,
    rules_file: Option<&'static str>,
    waits: Waits,
}

/// How a program lets its agent wait for something that takes long, as tried out with Claude Code 2.1, OpenCode 2.7, Codex 0.179 and Antigravity 1.6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Waits {
    /// A command runs in the background, and its end wakes the agent. It may run for as long as possible if the agent is told this.
    InBackground(&'static str),
    /// Nothing wakes the agent, so it has to stay in its turn.
    InTurn,
}

impl AgentProgram {
    pub const ALL: [Self; 4] = [
        Self::ClaudeCode,
        Self::Codex,
        Self::OpenCode,
        Self::Antigravity,
    ];

    /// The one whose Riggy agents without one of their own borrow. It also comes when the user wants to see Riggy and no agent is there.
    pub const HOST: Self = Self::ClaudeCode;

    const fn traits(self) -> Traits {
        match self {
            Self::ClaudeCode => Traits {
                name: "Claude Code",
                key: "claude_code",
                enters: Some(&["claude", "mcp", "add", "--scope", "user"]),
                rules_file: Some("~/.claude/CLAUDE.md"),
                waits: Waits::InBackground("with the longest `timeout` there is"),
            },
            Self::Codex => Traits {
                name: "Codex",
                key: "codex",
                enters: Some(&["codex", "mcp", "add"]),
                rules_file: Some("~/.codex/AGENTS.md"),
                waits: Waits::InTurn,
            },
            Self::OpenCode => Traits {
                name: "OpenCode",
                key: "opencode",
                enters: None,
                rules_file: None,
                // One that is given stops the command.
                waits: Waits::InBackground("with no `timeout`"),
            },
            Self::Antigravity => Traits {
                name: "Antigravity",
                key: "antigravity",
                enters: Some(&["agy", "mcp", "add"]),
                // An [always-active global rules file](https://antigravity.google/docs/rules/#global-rules).
                rules_file: Some("~/.gemini/AGENTS.md"),
                // It sends a command that takes long to the background by itself. A `NotificationTimeoutSeconds` would wake it without news, and its [sandbox](https://antigravity.google/docs/sandbox/) hides Riggy's socket. If its permissions allow every command, there is no sandbox and the tool has no such parameter.
                waits: Waits::InBackground(
                    "with no `NotificationTimeoutSeconds`, and with `BypassSandbox` true if the tool has that parameter",
                ),
            },
        }
    }

    /// As the user knows it.
    pub const fn name(self) -> &'static str {
        self.traits().name
    }

    /// As the settings name it, which never changes.
    pub const fn key(self) -> &'static str {
        self.traits().key
    }

    /// The command of its own that enters an MCP server for all projects of the user, without the server.
    pub const fn enters(self) -> Option<&'static [&'static str]> {
        self.traits().enters
    }

    /// The usual file with the user's rules for all projects, which it reads at the start of every conversation; none if Riggy has no section for it.
    pub const fn rules_file(self) -> Option<&'static str> {
        self.traits().rules_file
    }

    pub const fn waits(self) -> Waits {
        self.traits().waits
    }

    /// Recognises the name from an agent's MCP connection.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|program| program.name().eq_ignore_ascii_case(name))
    }

    /// The program whose Riggy speaks for the agent with this name.
    pub fn for_name(name: &str) -> Self {
        Self::named(name).unwrap_or(Self::HOST)
    }

    pub fn is_host(self) -> bool {
        self == Self::HOST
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_settings_name_each_program_by_its_key() {
        for program in AgentProgram::ALL {
            assert_eq!(serde_json::to_value(program).unwrap(), program.key());
        }
    }
}
