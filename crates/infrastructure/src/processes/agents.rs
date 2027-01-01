//! The commands with which agents take in MCP servers.

use std::process::Stdio;
use std::sync::mpsc;
use std::time::Duration;

use riggy_domain::agent_programs::{AgentProgram, Entered};
use riggy_domain::messages::McpServer;
use riggy_domain::ports::AgentPrograms;

use super::codex;
use super::tools::command;

/// How long such a command may take. Both need less than a second.
const PATIENCE: Duration = Duration::from_secs(20);

pub struct InstalledAgents;

impl AgentPrograms for InstalledAgents {
    /// Those that can take in a server.
    fn installed(&self) -> Vec<AgentProgram> {
        let is_there = |agent: &AgentProgram| {
            let own = agent.enters().and_then(|words| words.first());
            own.is_some_and(|program| command(&[(*program).into()]).is_ok())
        };
        AgentProgram::ALL.into_iter().filter(is_there).collect()
    }

    fn enter(
        &self,
        agent: AgentProgram,
        server: McpServer,
        start: &[String],
    ) -> Result<Entered, String> {
        let mut command = command(
            &agent
                .entering(server, start)
                .ok_or("It has no command for this")?,
        )?;
        command.stdin(Stdio::null());
        let (sender, done) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(command.output());
        });
        let output = done
            .recv_timeout(PATIENCE)
            .map_err(|_| format!("{} does not answer", agent.name()))?
            .map_err(|err| err.to_string())?;
        if output.status.success() {
            return Ok(Entered::Added);
        }
        let said = [output.stderr, output.stdout].concat();
        let said = String::from_utf8_lossy(&said);
        // Claude Code refuses a second entry with the same name; Codex replaces the first.
        if said.contains("already exists") {
            return Ok(Entered::WasThere);
        }
        let reason = said.lines().map(str::trim).find(|line| !line.is_empty());
        Err(reason.unwrap_or("It gives no reason").into())
    }

    fn is_codex_held(&self, command: &str) -> Option<bool> {
        codex::program().map(|_| codex::is_held(command))
    }

    fn hold_codex(&self, command: &str, is_on: bool) -> Result<(), String> {
        codex::hold(command, is_on)
    }
}
