//! What each agent has to be told, so that it starts Riggy's MCP server.

use serde_json::{Value, json};

pub struct Entry {
    pub agent: &'static str,
    /// Where the text belongs.
    pub place: &'static str,
    pub text: String,
}

impl Entry {
    pub const COUNT: usize = 4;
}

/// The entries for `command`, a program with its arguments.
pub fn entries(command: &[String]) -> [Entry; Entry::COUNT] {
    let line = command
        .iter()
        .map(|word| quoted(word))
        .collect::<Vec<_>>()
        .join(" ");
    let (program, arguments) = command
        .split_first()
        .map_or(("", &[][..]), |(program, rest)| (program.as_str(), rest));
    [
        Entry {
            agent: "Claude Code",
            place: "Enter this in a terminal",
            text: format!("claude mcp add --scope user riggy -- {line}"),
        },
        Entry {
            agent: "Codex",
            place: "Enter this in a terminal",
            text: format!("codex mcp add riggy -- {line}"),
        },
        Entry {
            agent: "Zed",
            place: "Add this to its settings.json",
            text: member(
                "context_servers",
                json!({ "riggy": { "command": program, "args": arguments } }),
            ),
        },
        Entry {
            agent: "OpenCode 2",
            place: "Add this to ~/.config/opencode/opencode.json",
            text: member(
                "mcp",
                json!({ "servers": { "riggy": { "type": "local", "command": command } } }),
            ),
        },
    ]
}

/// One line that can be pasted between others of a JSON file.
fn member(name: &str, value: Value) -> String {
    format!("\"{name}\": {value}")
}

/// `word` as a shell reads it.
fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "/._-+".contains(c);
    if !word.is_empty() && word.chars().all(is_plain) {
        word.into()
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_agent_gets_the_command_in_its_own_form() {
        let command = ["/my apps/Riggy.AppImage", "mcp"].map(String::from);
        let [claude, codex, zed, opencode] = entries(&command).map(|entry| entry.text);
        assert_eq!(
            claude,
            "claude mcp add --scope user riggy -- '/my apps/Riggy.AppImage' mcp"
        );
        assert_eq!(
            codex,
            "codex mcp add riggy -- '/my apps/Riggy.AppImage' mcp"
        );
        assert_eq!(
            zed,
            r#""context_servers": {"riggy":{"args":["mcp"],"command":"/my apps/Riggy.AppImage"}}"#
        );
        assert_eq!(
            opencode,
            r#""mcp": {"servers":{"riggy":{"command":["/my apps/Riggy.AppImage","mcp"],"type":"local"}}}"#
        );
    }
}
