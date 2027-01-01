//! The agents Riggy works for and what they are doing.

use std::fmt;
use std::str::FromStr;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::language::Language;

/// What an agent says it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentState {
    /// It works and needs nothing.
    Working,
    /// Something it has started runs, such as a script or another agent, and it has nothing to do until that ends.
    Waiting,
    /// It waits for an answer of the user.
    Question,
    /// It waits for the user to approve a plan.
    Plan,
    /// It has finished.
    Done,
}

impl AgentState {
    pub const ALL: [Self; 5] = [
        Self::Working,
        Self::Waiting,
        Self::Question,
        Self::Plan,
        Self::Done,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Question => "question",
            Self::Plan => "plan",
            Self::Done => "done",
        }
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for AgentState {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|state| state.name() == name)
            .ok_or_else(|| format!("unknown state {name:?}"))
    }
}

/// Tells the agents apart that are connected at the same time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentId(pub u64);

impl AgentId {
    /// Belongs to no agent; theirs start at 1.
    pub const NOBODY: Self = Self(0);
}

/// Who has connected to the core for an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caller {
    pub id: AgentId,
    /// The name of the agent's program, such as "Claude Code".
    pub name: String,
    /// The process numbers of the programs that started this one, its parent first. They tell which servers belong to the same agent.
    pub ancestors: Vec<u32>,
}

/// An agent from its first message until its connection ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSession {
    pub id: AgentId,
    /// The name of the agent's program, such as "Claude Code".
    pub name: String,
    pub state: AgentState,
    /// Its latest message.
    pub text: String,
}

/// The agent Riggy works for now, or worked for last.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Present {
    /// Changes when the message comes again, even with the same words. Other programs keep their bubbles as they were.
    pub message: u64,
    pub session: AgentSession,
    /// A state the user tries or a message replayed after its agent has left.
    #[serde(default)]
    pub preview: bool,
    /// What Riggy shows about its work for another agent. Nobody has said it.
    #[serde(default)]
    pub note: Option<Note>,
    /// The user has seen its message long enough, or saw it before Riggy moved to another place. Riggy does not show it large again and only hints at it.
    pub known: bool,
}

/// A few words about a task, such as its name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    /// Each has its own, also with the same words.
    pub number: u64,
    pub text: String,
}

/// What an agent tells the user, and what it is doing meanwhile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    pub text: String,
    pub language: Language,
    pub state: AgentState,
    /// None if the user has neither greeted the agent nor said goodbye.
    pub user: Option<Visit>,
}

/// What the user has said about their own coming and going.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Visit {
    Arrives,
    Leaves,
}

impl Visit {
    pub const ALL: [Self; 2] = [Self::Arrives, Self::Leaves];

    pub fn name(self) -> &'static str {
        match self {
            Self::Arrives => "arrives",
            Self::Leaves => "leaves",
        }
    }
}

impl FromStr for Visit {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|visit| visit.name() == name)
            .ok_or_else(|| format!("unknown value {name:?} for `user`"))
    }
}

/// What an agent has said last that it is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said {
    pub state: AgentState,
    pub ago: Duration,
}

/// A web page an agent wants the user to see.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Page {
    pub url: String,
    pub reason: PageReason,
    /// What Riggy says about it.
    pub text: String,
    pub language: Language,
}

/// Why the user should see a page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageReason {
    /// The agent needs the user's sign-in.
    SignIn,
    /// The page wants to know that a human is there.
    Check,
    /// It is what the user has asked for.
    Result,
}

impl PageReason {
    pub const ALL: [Self; 3] = [Self::SignIn, Self::Check, Self::Result];

    pub fn name(self) -> &'static str {
        match self {
            Self::SignIn => "sign_in",
            Self::Check => "check",
            Self::Result => "result",
        }
    }

    /// Whether the agent cannot go on before the user has done something.
    pub fn needs_user(self) -> bool {
        self != Self::Result
    }
}

impl FromStr for PageReason {
    type Err = String;

    fn from_str(name: &str) -> Result<Self, String> {
        Self::ALL
            .into_iter()
            .find(|reason| reason.name() == name)
            .ok_or_else(|| format!("unknown reason {name:?}"))
    }
}
