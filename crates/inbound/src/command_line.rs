//! The command line of `riggy`.

pub const USAGE: &str = "\
Usage:
  riggy        start Riggy
  riggy mcp    MCP server (stdio) for an AI agent, also available as riggy-mcp";

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    Core,
    Mcp,
    Help,
}

/// The invocation that `args` ask for, the first being the name the program was started with: as `riggy-mcp` it is the MCP server.
pub fn invocation(args: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.into_iter();
    let program = args.next().unwrap_or_default();
    let mcp = program.rsplit('/').next() == Some("riggy-mcp");
    match args.next().as_deref() {
        None if mcp => Ok(Invocation::Mcp),
        None => Ok(Invocation::Core),
        Some("mcp") if !mcp => Ok(Invocation::Mcp),
        Some("help" | "--help" | "-h") => Ok(Invocation::Help),
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Invocation, String> {
        invocation(line.split(' ').map(str::to_owned))
    }

    #[test]
    fn the_name_of_the_program_chooses_the_mcp_server() {
        assert_eq!(parsed("/usr/bin/riggy"), Ok(Invocation::Core));
        assert_eq!(parsed("/usr/bin/riggy-mcp"), Ok(Invocation::Mcp));
        assert_eq!(parsed("riggy mcp"), Ok(Invocation::Mcp));
        assert!(parsed("riggy dance").is_err());
    }
}
