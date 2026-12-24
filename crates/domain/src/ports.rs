//! What Riggy's services need from outside and offer to it. Adapters implement these traits; which one is used is decided where a process starts.

use std::fmt;
use std::time::Duration;

use crate::agent::{AgentId, Message};
use crate::messages::{Answer, Event, Request};
use crate::settings::{Settings, Words};

/// What Riggy learns from an agent, whatever way it takes.
pub trait AgentEvents: Send + Sync {
    /// The agent called `name` tells the user something. Its first message starts its session.
    fn spoke(&self, agent: AgentId, name: &str, message: Message) -> Answer;
    /// The agent is gone.
    fn left(&self, agent: AgentId);
}

/// Where the user's choices are kept.
pub trait SettingsStore: Send + Sync {
    /// The defaults where nothing is kept yet or it cannot be read.
    fn settings(&self) -> Settings;
    fn keep(&self, settings: &Settings) -> Result<(), String>;
    /// The user's own word list. It is read each time, since the user may edit it at any moment.
    fn words(&self) -> Words;
}

/// A client's connection to the core.
pub trait CoreLink: Send {
    fn send(&mut self, request: &Request) -> Result<(), LinkClosed>;
    /// The next event, or none if none arrives within `wait`.
    fn event(&mut self, wait: Duration) -> Result<Option<Event>, LinkClosed>;
}

/// The core does not run, has quit or refused the connection.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkClosed(pub String);

impl fmt::Display for LinkClosed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for LinkClosed {}
