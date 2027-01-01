//! The roles that agents can have when they work together. What each of them is told and may do is in `inbound/src/mcp/roles`.

/// What an agent is when agents hand work to each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// It hands out tasks.
    Employer,
    /// It does them.
    Employee,
}
