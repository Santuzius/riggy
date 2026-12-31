//! What each agent has to be told, so that it starts Riggy's MCP servers.

use serde_json::{Value, json};

/// The name of a server and the program that starts it, with its arguments.
pub type Server = (&'static str, Vec<String>);

pub struct Entry {
    pub agent: &'static str,
    /// Where the text belongs.
    pub place: &'static str,
    pub text: String,
}

impl Entry {
    pub const COUNT: usize = 5;
}

/// The entries for `servers`.
pub fn entries(servers: &[Server]) -> [Entry; Entry::COUNT] {
    // One command per server.
    let lines = |add: &str| {
        let line = |(name, command): &Server| {
            let words: Vec<_> = command.iter().map(|word| quoted(word)).collect();
            format!("{add} {name} -- {}", words.join(" "))
        };
        servers.iter().map(line).collect::<Vec<_>>().join("\n")
    };
    // One object with every server.
    let members = |described: fn(&[String]) -> Value| -> Value {
        let member = |(name, command): &Server| ((*name).to_owned(), described(command));
        Value::Object(servers.iter().map(member).collect())
    };
    [
        Entry {
            agent: "Claude Code",
            place: "Enter this in a terminal",
            text: lines("claude mcp add --scope user"),
        },
        Entry {
            agent: "Codex",
            place: "Enter this in a terminal",
            text: lines("codex mcp add"),
        },
        Entry {
            agent: "Zed",
            place: "Add this to its settings.json",
            text: member("context_servers", members(started)),
        },
        Entry {
            agent: "OpenCode 2",
            place: "Add this to ~/.config/opencode/opencode.json",
            text: member(
                "mcp",
                json!({ "servers": members(|command| json!({ "type": "local", "command": command })) }),
            ),
        },
        Entry {
            agent: "Other agents",
            place: "Most take this form in their settings for MCP servers",
            text: member("mcpServers", members(started)),
        },
    ]
}

/// The program apart from its arguments.
fn started(command: &[String]) -> Value {
    json!({ "command": command.first(), "args": command.get(1..) })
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
        let speaking = ("riggy", command.to_vec());
        let [claude, codex, zed, opencode, other] =
            entries(std::slice::from_ref(&speaking)).map(|entry| entry.text);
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
        assert_eq!(
            other,
            r#""mcpServers": {"riggy":{"args":["mcp"],"command":"/my apps/Riggy.AppImage"}}"#
        );
        let browsing = (
            "riggy-browser",
            ["riggy", "mcp", "browser"].map(String::from).to_vec(),
        );
        let [_, codex, zed, ..] = entries(&[speaking, browsing]).map(|entry| entry.text);
        assert_eq!(
            codex,
            "codex mcp add riggy -- '/my apps/Riggy.AppImage' mcp\ncodex mcp add riggy-browser -- riggy mcp browser"
        );
        assert!(
            zed.ends_with(r#"},"riggy-browser":{"args":["mcp","browser"],"command":"riggy"}}"#)
        );
    }
}
