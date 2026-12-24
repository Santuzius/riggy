//! What Riggy's services need from outside and offer to it. Adapters implement these traits; which one is used is decided where a process starts.

use std::fmt;
use std::time::Duration;

use crate::agent::{AgentId, Message};
use crate::messages::{Answer, Event, Request};

/// What Riggy learns from an agent, whatever way it takes.
pub trait AgentEvents: Send + Sync {
    /// The agent called `name` tells the user something. Its first message starts its session.
    fn spoke(&self, agent: AgentId, name: &str, message: Message) -> Answer;
    /// The agent is gone.
    fn left(&self, agent: AgentId);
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
