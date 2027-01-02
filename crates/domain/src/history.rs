//! What the agents have told the user and given each other to do, for the chat in the window.

use serde::{Deserialize, Serialize};

use crate::agent::AgentState;
use crate::language::Language;

/// One line of the chat.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Rises from entry to entry, also after a restart.
    pub number: u64,
    /// In seconds since 1970, UTC.
    pub at: u64,
    /// The name of the agent's program, such as "Claude Code".
    pub agent: String,
    #[serde(flatten)]
    pub what: Told,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// The agent has told the user this.
    Said {
        text: String,
        language: Language,
        state: AgentState,
    },
    /// The agent has given this employee a task with this name.
    Gave { employee: String, task: String },
}

/// How long entries are saved on this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Keeping {
    /// Not at all. They are there until Riggy ends.
    #[serde(rename = "off")]
    Off,
    /// Until the next day begins.
    #[serde(rename = "day")]
    Day,
    #[serde(rename = "7_days")]
    Days7,
    #[serde(rename = "14_days")]
    Days14,
    #[default]
    #[serde(rename = "30_days")]
    Days30,
}

impl Keeping {
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::Day,
        Self::Days7,
        Self::Days14,
        Self::Days30,
    ];

    /// Older entries than this go, when it is `now` and today has begun at `midnight`; none if all stay.
    pub fn since(self, now: u64, midnight: u64) -> Option<u64> {
        let days = |days: u64| Some(now.saturating_sub(days * 24 * 60 * 60));
        match self {
            Self::Off => None,
            Self::Day => Some(midnight),
            Self::Days7 => days(7),
            Self::Days14 => days(14),
            Self::Days30 => days(30),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageSettings {
    pub keep: Keeping,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_go_when_their_time_is_over() {
        let day = 24 * 60 * 60;
        let (now, midnight) = (100 * day + 500, 100 * day);
        assert_eq!(Keeping::Off.since(now, midnight), None);
        assert_eq!(Keeping::Day.since(now, midnight), Some(midnight));
        assert_eq!(Keeping::Days7.since(now, midnight), Some(93 * day + 500));
        // A clock that has not been set yet.
        assert_eq!(Keeping::Days30.since(5, 0), Some(0));
    }

    #[test]
    fn entries_keep_their_written_form() {
        let entry = Entry {
            number: 7,
            at: 1_798_900_000,
            agent: "Codex".into(),
            what: Told::Said {
                text: "Hi".into(),
                language: Language::English,
                state: AgentState::Done,
            },
        };
        let line = r#"{"number":7,"at":1798900000,"agent":"Codex","said":{"text":"Hi","language":"en","state":"done"}}"#;
        assert_eq!(serde_json::to_string(&entry).unwrap(), line);
        assert_eq!(serde_json::from_str::<Entry>(line).unwrap(), entry);
    }
}
