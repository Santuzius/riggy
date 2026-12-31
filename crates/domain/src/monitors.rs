//! What the monitors of a room show. The core decides it, the view draws it.

use serde::{Deserialize, Serialize};

use crate::agent::{AgentSession, Present};
use crate::agent_programs::AgentProgram;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Content {
    /// Nobody has anything to show there.
    Nobody,
    /// What this agent does and has said last.
    Session(AgentSession),
}

/// The sessions at home, at the second spot and on the console monitor, in that order. The first Riggy also stands for other programs while Claude Code is away.
pub fn room_places(programs: &[Present]) -> [Option<&Present>; 3] {
    let named = |program: AgentProgram| {
        programs.iter().find(|present| {
            !present.preview && AgentProgram::named(&present.session.name) == Some(program)
        })
    };
    let first = named(AgentProgram::ClaudeCode).or_else(|| {
        programs.iter().find(|present| {
            present.preview || AgentProgram::further(&present.session.name).is_none()
        })
    });
    let mut further = AgentProgram::ALL
        .into_iter()
        .filter(|program| !program.is_first())
        .filter_map(named);
    [first, further.next(), further.next()]
}
