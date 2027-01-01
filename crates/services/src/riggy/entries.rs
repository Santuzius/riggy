//! What Riggy writes into the files of the agent programs: its MCP servers, its rules and the command that holds Codex.

use riggy_domain::agent_programs::{AgentProgram, Entered};
use riggy_domain::messages::{Event, McpServer};
use riggy_domain::rules;
use riggy_domain::skills::Skill;

use super::Riggy;

impl Riggy {
    /// Tells the agent about these servers with its own command, and the audience what became of it.
    pub fn enter(&self, agent: AgentProgram, servers: &[McpServer]) {
        let starts = self.servers();
        let name = agent.name();
        let mut kept = Vec::new();
        for &server in servers {
            match self.agents.enter(agent, server, starts.start(server)) {
                Ok(Entered::Added) => {}
                Ok(Entered::WasThere) => kept.push(server.name()),
                Err(reason) => {
                    let outcome = format!("This did not work: {reason}");
                    return self.audience.tell(&Event::Entered { agent, outcome });
                }
            }
        }
        let outcome = if kept.is_empty() {
            format!("{name} knows Riggy now. Start it anew.")
        } else {
            format!(
                "{name} already had an entry for {}, which stays as it is.",
                kept.join(" and ")
            )
        };
        self.audience.tell(&Event::Entered { agent, outcome });
    }

    /// Whether Codex runs Riggy's command at the end of each turn, as its own settings say now.
    pub fn wakes_codex(&self) -> bool {
        let command = self.servers().holding_codex();
        self.agents.is_codex_held(&command).unwrap_or_default()
    }

    /// Has Codex run Riggy's command at the end of each turn, or not any more.
    pub fn wake_codex(&self, is_on: bool) {
        let command = self.servers().holding_codex();
        if let Err(reason) = self.agents.hold_codex(&command, is_on) {
            self.complain(format!("Codex's settings could not be changed: {reason}"));
        }
        self.change_offer(|offer| offer.wakes_codex = self.agents.is_codex_held(&command));
    }

    /// Brings the sections with rules up to date, which depend on the settings and the skills. One that the user does not want any more is taken out.
    pub fn look_after_rules(&self) {
        let mut kept = self.rules.lock().unwrap();
        let settings = self.settings();
        let skills = if settings.hand_out_skills() {
            self.agent_files.skills(settings.skills.folder())
        } else {
            Vec::new()
        };
        let mut trouble = Vec::new();
        for agent in AgentProgram::ALL {
            let file = settings.rules.file(agent);
            if let Some(before) = kept.remove(&agent).filter(|it| Some(&**it) != file)
                && let Err(reason) = self.agent_files.keep_section(&before, None)
            {
                self.complain(reason);
            }
            if let Some(file) = file {
                let section = rules::section(agent, &settings, &skills);
                match self.agent_files.keep_section(file, Some(&section)) {
                    Ok(()) => drop(kept.insert(agent, file.into())),
                    Err(reason) => trouble.push((agent, reason)),
                }
            }
        }
        self.change_offer(|offer| {
            offer.skills = skills.iter().map(Skill::outline).collect();
            offer.rules_trouble = trouble;
        });
    }
}
