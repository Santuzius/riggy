//! What has to be entered where, so that an agent starts Riggy's MCP servers.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{McpServer, Servers, quoted};
use riggy_domain::settings::Settings;
use serde_json::{Value, json};

/// Where the user enters the servers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Host {
    /// [Passes its servers on](https://zed.dev/docs/ai/mcp) to all agents in it.
    #[default]
    Zed,
    Agent(AgentProgram),
    Other,
}

impl Host {
    /// Zed first, since one entry there counts for several agents, and then the agents the user works with.
    pub fn offered(settings: &Settings) -> Vec<Self> {
        let agents = settings.agents.used.iter().copied().map(Self::Agent);
        let agents = [Self::Zed].into_iter().chain(agents);
        agents.chain([Self::Other]).collect()
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Zed => "Zed (recommended)",
            Self::Agent(agent) => agent.name(),
            Self::Other => "Other agents",
        }
    }

    /// The agent, if it has a command of its own for this, with which Riggy can enter the servers.
    pub fn program(self) -> Option<AgentProgram> {
        match self {
            Self::Agent(agent) => agent.enters().map(|_| agent),
            Self::Zed | Self::Other => None,
        }
    }
}

pub struct Entry {
    /// Where the text belongs.
    pub place: &'static str,
    pub text: String,
}

/// What has to be entered there for these servers, which `start` starts.
pub fn entry(host: Host, servers: &[McpServer], start: &Servers) -> Entry {
    if let Some(program) = host.program() {
        let commands = servers.iter().map(|&server| {
            let words = program.entering(server, start.start(server));
            let words = words.unwrap_or_default();
            let words: Vec<_> = words.iter().map(|word| quoted(word)).collect();
            words.join(" ")
        });
        return Entry {
            place: "Enter this in a terminal:",
            text: commands.collect::<Vec<_>>().join("\n"),
        };
    }
    // Members of a JSON object that can be pasted between others.
    let members = |form: fn(&[String]) -> Value| {
        let members = servers.iter().map(|&server| {
            let value = form(start.start(server));
            format!("\"{}\": {value}", server.name())
        });
        members.collect::<Vec<_>>().join(",\n")
    };
    let started = |start: &[String]| json!({ "command": start.first(), "args": start.get(1..) });
    match host {
        Host::Zed => {
            let indented = members(started).replace('\n', "\n  ");
            Entry {
                place: "Open Zed's settings with the action \"zed: open settings file\" and add this. If \"context_servers\" is there already, add only what is in it:",
                text: format!("\"context_servers\": {{\n  {indented}\n}}"),
            }
        }
        Host::Agent(_) => Entry {
            place: "Add this to \"servers\" under \"mcp\" in ~/.config/opencode/opencode.json:",
            text: members(|start| json!({ "type": "local", "command": start })),
        },
        Host::Other => Entry {
            place: "Most take this form in their settings, under \"mcpServers\":",
            text: members(started),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_gets_the_servers_in_its_own_form() {
        let command = |word: &str| ["/my apps/Riggy.AppImage", "mcp", word].map(String::from);
        let start = Servers {
            browsing: command("browser").into(),
            searching: command("search").into(),
            ..Servers::default()
        };
        let servers = [McpServer::Searching, McpServer::Browsing];
        let text = |host| entry(host, &servers, &start).text;
        assert_eq!(
            text(Host::Agent(AgentProgram::ClaudeCode)),
            "claude mcp add --scope user riggy-search -- '/my apps/Riggy.AppImage' mcp search\nclaude mcp add --scope user riggy-browser -- '/my apps/Riggy.AppImage' mcp browser"
        );
        let started = r#""riggy-search": {"args":["mcp","search"],"command":"/my apps/Riggy.AppImage"},
  "riggy-browser": {"args":["mcp","browser"],"command":"/my apps/Riggy.AppImage"}"#;
        assert_eq!(
            text(Host::Zed),
            format!("\"context_servers\": {{\n  {started}\n}}")
        );
        assert_eq!(text(Host::Other), started.replace("\n  ", "\n"));
        assert_eq!(
            entry(Host::Agent(AgentProgram::OpenCode), &servers[1..], &start).text,
            r#""riggy-browser": {"command":["/my apps/Riggy.AppImage","mcp","browser"],"type":"local"}"#
        );
    }

    #[test]
    fn only_agents_of_the_user_are_offered() {
        let mut settings = Settings::fresh();
        assert_eq!(Host::offered(&settings), [Host::Zed, Host::Other]);
        settings.agents.use_agent(AgentProgram::Codex, true);
        let codex = Host::Agent(AgentProgram::Codex);
        assert_eq!(Host::offered(&settings), [Host::Zed, codex, Host::Other]);
    }
}
