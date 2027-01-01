//! Skills: instructions for one kind of task each. The user collects them in a folder, and Riggy hands them to every agent.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::agent_programs::AgentProgram;

/// The skills of the user, and when agents get them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillSettings {
    /// Holds a folder for each skill; empty for [`SkillSettings::USUAL_FOLDER`].
    pub folder: String,
    /// By the names of the skills. One that is missing here is there when it is needed.
    pub uses: BTreeMap<String, SkillUse>,
}

impl SkillSettings {
    /// One of Riggy alone: an agent that has the same skills in a folder of its own lists them a second time.
    pub const USUAL_FOLDER: &str = "~/.config/riggy/skills";

    pub fn folder(&self) -> &str {
        if self.folder.is_empty() {
            Self::USUAL_FOLDER
        } else {
            &self.folder
        }
    }

    pub fn use_of(&self, skill: &str) -> SkillUse {
        self.uses.get(skill).copied().unwrap_or_default()
    }

    /// Those that this agent follows all the time, and those that it loads for a task.
    pub fn sorted<'a>(
        &self,
        skills: &'a [Skill],
        agent: Option<AgentProgram>,
    ) -> (Vec<&'a Skill>, Vec<&'a Skill>) {
        let wanted = skills
            .iter()
            .filter(|skill| self.use_of(&skill.name) != SkillUse::Off);
        wanted.partition(|skill| self.use_of(&skill.name).is_always_for(agent))
    }
}

/// When agents get a skill.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SkillUse {
    Off,
    /// They know what it is for and load it when a task fits.
    #[default]
    WhenNeeded,
    /// They follow it all the time.
    Always,
    /// Claude Code follows it all the time, the others when it is needed.
    AlwaysClaudeCode,
    /// The same with Codex.
    AlwaysCodex,
    /// The same with Antigravity.
    AlwaysAntigravity,
}

impl SkillUse {
    fn is_always_for(self, agent: Option<AgentProgram>) -> bool {
        match self {
            Self::Off | Self::WhenNeeded => false,
            Self::Always => true,
            Self::AlwaysClaudeCode => agent == Some(AgentProgram::ClaudeCode),
            Self::AlwaysCodex => agent == Some(AgentProgram::Codex),
            Self::AlwaysAntigravity => agent == Some(AgentProgram::Antigravity),
        }
    }
}

/// What is known about a skill without reading it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillOutline {
    pub name: String,
    /// What it is for, in the words of its author.
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// The instructions, without the header.
    pub text: String,
    /// The file with the instructions.
    pub file: String,
    /// The folder of the skill, if there is more in it that the instructions may name.
    pub folder: Option<String>,
}

impl Skill {
    /// Reads the text of a `SKILL.md` as the [specification](https://agentskills.io/specification) has it. The header is YAML there, but many skills have colons in their description, which YAML forbids; here they count as text.
    pub fn read(text: &str, folder_name: &str, file: String, folder: Option<String>) -> Self {
        let text = text.replace("\r\n", "\n");
        let (header, instructions) = text
            .strip_prefix("---\n")
            .and_then(|rest| rest.split_once("\n---\n"))
            .unwrap_or(("", &text));
        let name = value(header, "name").unwrap_or_else(|| folder_name.into());
        Self {
            name,
            description: value(header, "description").unwrap_or_default(),
            text: instructions.trim().into(),
            file,
            folder,
        }
    }

    pub fn outline(&self) -> SkillOutline {
        SkillOutline {
            name: self.name.clone(),
            description: self.description.clone(),
        }
    }
}

/// The value of `key` in a header, on one line whatever its form there; none if it is empty.
fn value(header: &str, key: &str) -> Option<String> {
    let mut lines = header.lines();
    let first = lines.find_map(|line| line.strip_prefix(key)?.strip_prefix(':'))?;
    let first = first.trim();
    // `>` and `|`, with a sign or without, say that the text follows.
    let is_block = first.starts_with(['>', '|']) && first.len() <= 3;
    let more = lines.take_while(|line| line.starts_with([' ', '\t']) || line.is_empty());
    let words: Vec<&str> = (!is_block)
        .then_some(first)
        .into_iter()
        .chain(more)
        .flat_map(str::split_whitespace)
        .collect();
    let value = words.join(" ");
    let quoted = ['"', '\''].iter().find_map(|&quote| {
        let inner = value.strip_prefix(quote)?.strip_suffix(quote)?;
        Some(match quote {
            '"' => inner.replace("\\\"", "\""),
            _ => inner.replace("''", "'"),
        })
    });
    Some(quoted.unwrap_or(value)).filter(|value| !value.is_empty())
}

/// `text` with at most this many characters, cut between two words.
pub fn shortened(text: &str, longest: usize) -> String {
    if text.chars().count() <= longest {
        return text.into();
    }
    let kept: String = text.chars().take(longest.saturating_sub(1)).collect();
    let whole = kept
        .rsplit_once(' ')
        .map_or(kept.as_str(), |(words, _)| words);
    format!("{}…", whole.trim_end_matches([',', ';', ':', '.', ' ']))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Skill {
        Skill::read(text, "folder", "SKILL.md".into(), None)
    }

    #[test]
    fn a_skill_is_read_whatever_the_form_of_its_header() {
        let plain = read(
            "---\nname: tutoring\nlicense: MIT\ndescription: Teach: step by step\n---\n\n# Tutoring\n\nAsk.\n",
        );
        assert_eq!(plain.name, "tutoring");
        assert_eq!(plain.description, "Teach: step by step");
        assert_eq!(plain.text, "# Tutoring\n\nAsk.");
        let quoted = read("---\nname: 'a'\ndescription: \"Say \\\"hi\\\"\"\n---\nText");
        assert_eq!((&*quoted.name, &*quoted.description), ("a", "Say \"hi\""));
        let folded = read("---\r\ndescription: >-\r\n  One\r\n  two\r\nname: b\r\n---\r\nText");
        assert_eq!((&*folded.name, &*folded.description), ("b", "One two"));
        let bare = read("# Only text");
        assert_eq!((&*bare.name, &*bare.text), ("folder", "# Only text"));
    }

    #[test]
    fn a_skill_can_be_for_one_agent_all_the_time() {
        let skills = ["a", "b", "c", "d"].map(|name| read(&format!("---\nname: {name}\n---\n")));
        let settings = SkillSettings {
            uses: [
                ("a".into(), SkillUse::Always),
                ("b".into(), SkillUse::AlwaysClaudeCode),
                ("c".into(), SkillUse::Off),
            ]
            .into(),
            ..Default::default()
        };
        let names = |agent| {
            let (always, needed) = settings.sorted(&skills, agent);
            [always, needed].map(|skills| skills.iter().map(|s| s.name.clone()).collect::<String>())
        };
        assert_eq!(names(Some(AgentProgram::ClaudeCode)), ["ab", "d"]);
        assert_eq!(names(Some(AgentProgram::Codex)), ["a", "bd"]);
        assert_eq!(names(None), ["a", "bd"]);
    }

    #[test]
    fn long_texts_end_between_two_words() {
        assert_eq!(shortened("Teach the user", 14), "Teach the user");
        assert_eq!(shortened("Teach, the user", 12), "Teach, the…");
        assert_eq!(shortened("Teach, the user", 9), "Teach…");
    }
}
