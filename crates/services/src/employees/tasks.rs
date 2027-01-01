//! What employers, employees and the user learn about each other: tasks, reports and news.

use std::fmt;
use std::time::Duration;

use riggy_domain::agent::{AgentId, Caller};

/// What an employee says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct About {
    pub model: String,
    /// Where it works.
    pub folder: String,
    /// The name its program gives to the conversation, if it tells this.
    pub thread: Option<String>,
}

/// How agents and the user tell tasks apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Title {
    pub number: u32,
    /// A few words of the agent that sends it, for the user.
    pub name: String,
}

impl fmt::Display for Title {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} \"{}\"", self.number, self.name)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub title: Title,
    /// None once this agent is gone; nobody gets the reports then.
    pub(super) from: Option<AgentId>,
    /// The name of the agent that sends it.
    pub sender: String,
    pub text: String,
}

/// What an employee gets when it asks for a task.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    Task(Task),
    /// It has got this one already and not reported on it.
    Again(Task),
    /// None has come while it waited; for this long it has had nothing to do.
    Nothing(Duration),
    /// It is gone.
    Over,
}

/// Why an employee need not be held any longer at the end of its turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Released {
    /// This agent has a task for it.
    Task(String),
    /// The user has stopped it, so it waits no more.
    Stopped(Caller),
    /// It is no employee, has stopped waiting, or has ended its turn in the middle of a task.
    Free,
}

/// What an agent learns about a task it has sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub task: Title,
    pub employee: String,
    pub kind: ReportKind,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportKind {
    Done,
    /// It goes on with the task.
    Progress,
    /// It has left before it was done.
    Left,
}

/// Why an employer need not wait any longer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum News {
    /// A task is done, or its employee has left. What the employees have told meanwhile is there too.
    Reports(Vec<Report>),
    /// This employee has a task and has not called for long.
    Silent(String),
    /// Nobody has a task from this employer, and there are no reports.
    Nothing,
}

/// An employee as other agents see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    pub name: String,
    pub about: About,
    /// Its present task.
    pub task: Option<Title>,
    /// How many tasks wait for it.
    pub queued: usize,
    /// Whether it asks for a task just now.
    pub waits: bool,
    /// Whether it has stopped waiting, until the user writes to it.
    pub rests: bool,
    /// Whether it goes on with its task only after the user has answered.
    pub waits_for_user: bool,
    /// How long ago it called last.
    pub silence: Duration,
}
