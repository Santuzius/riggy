//! What each agent has to be told, so that it starts one of Riggy's MCP servers.

use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{McpServer, quoted};
use serde_json::{Value, json};

pub struct Entry {
    pub agent: &'static str,
    /// If it has a command of its own for this, with which Riggy can enter it.
    pub program: Option<AgentProgram>,
    /// Where the text belongs.
    pub place: &'static str,
    pub text: String,
}

/// The entries for this server, which `start` starts: a program with its arguments.
pub fn entries(server: McpServer, start: &[String]) -> Vec<Entry> {
    let command = |agent: AgentProgram| {
        let words = agent.entering(server, start).unwrap_or_default();
        let words: Vec<_> = words.iter().map(|word| quoted(word)).collect();
        Entry {
            agent: agent.name(),
            program: Some(agent),
            place: "Enter this in a terminal:",
            text: words.join(" "),
        }
    };
    // One line that can be pasted between others of a JSON file.
    let member = |agent, place, value: Value| Entry {
        agent,
        program: None,
        place,
        text: format!("\"{}\": {value}", server.name()),
    };
    let started = json!({ "command": start.first(), "args": start.get(1..) });
    vec![
        command(AgentProgram::ClaudeCode),
        command(AgentProgram::Codex),
        member(
            "OpenCode 2",
            "Add this to \"servers\" under \"mcp\" in ~/.config/opencode/opencode.json:",
            json!({ "type": "local", "command": start }),
        ),
        command(AgentProgram::Antigravity),
        member(
            "Zed",
            "Add this to \"context_servers\" in its settings.json:",
            started.clone(),
        ),
        member(
            "Other agents",
            "Most take this form in their settings, under \"mcpServers\":",
            started,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_gets_the_server_in_its_own_form() {
        let start = ["/my apps/Riggy.AppImage", "mcp", "browser"].map(String::from);
        let entries = entries(McpServer::Browsing, &start);
        let texts: Vec<_> = entries.iter().map(|entry| entry.text.as_str()).collect();
        let started =
            r#""riggy-browser": {"args":["mcp","browser"],"command":"/my apps/Riggy.AppImage"}"#;
        assert_eq!(
            texts,
            [
                "claude mcp add --scope user riggy-browser -- '/my apps/Riggy.AppImage' mcp browser",
                "codex mcp add riggy-browser -- '/my apps/Riggy.AppImage' mcp browser",
                r#""riggy-browser": {"command":["/my apps/Riggy.AppImage","mcp","browser"],"type":"local"}"#,
                "agy mcp add riggy-browser -- '/my apps/Riggy.AppImage' mcp browser",
                started,
                started,
            ]
        );
    }
}
