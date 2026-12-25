//! What the monitors of a room show. The core decides it, the view draws it.

use serde::{Deserialize, Serialize};

use crate::agent::AgentSession;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    /// Nobody has anything to show there.
    Waiting,
    /// What this agent does and has said last.
    Session(AgentSession),
}
