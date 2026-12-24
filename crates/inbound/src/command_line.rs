//! The command line of `riggy`.

use std::time::Duration;

use riggy_domain::language::Language;
use riggy_domain::messages::{Answer, Event, Request};
use riggy_domain::ports::{CoreLink, LinkClosed};

pub const USAGE: &str = "\
Usage:
  riggy                                start Riggy
  riggy say [--language CODE] TEXT     speak TEXT and wait until it has been played (CODE: en, de, ...; default en)
  riggy mcp                            MCP server (stdio) for an AI agent, also available as riggy-mcp
  riggy mcp --help                     what the MCP server tells the agent";

/// How long to wait for the core at a time.
const PATIENCE: Duration = Duration::from_secs(5);

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    Core,
    Mcp,
    McpHelp,
    Say { text: String, language: Language },
    Help,
}

/// The invocation that `args` ask for, the first being the name the program was started with: as `riggy-mcp` it is the MCP server.
pub fn invocation(args: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.into_iter().peekable();
    let program = args.next().unwrap_or_default();
    let mcp = program.rsplit('/').next() == Some("riggy-mcp")
        || args.next_if(|arg| arg == "mcp").is_some();
    match args.next().as_deref() {
        None if mcp => Ok(Invocation::Mcp),
        None => Ok(Invocation::Core),
        Some("help" | "--help" | "-h") if mcp => Ok(Invocation::McpHelp),
        Some("help" | "--help" | "-h") => Ok(Invocation::Help),
        Some("say") if !mcp => say(args),
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

fn say(mut args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    let mut language = Language::English;
    let mut words = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--language" | "-l" => {
                language = args.next().ok_or("--language needs a value")?.parse()?;
            }
            _ => words.push(arg),
        }
    }
    let text = words.join(" ");
    if text.trim().is_empty() {
        return Err("say needs a text".into());
    }
    Ok(Invocation::Say { text, language })
}

/// Has the core speak `text` and returns once it has been played.
pub fn speak(link: &mut dyn CoreLink, text: String, language: Language) -> Result<(), LinkClosed> {
    link.send(&Request::Say { text, language })?;
    let mut speaking = false;
    loop {
        match link.event(PATIENCE)? {
            Some(Event::Answer(Answer::Speaking)) => speaking = true,
            Some(Event::Answer(Answer::Silent(reason))) => return Err(LinkClosed(reason)),
            Some(Event::Played) => return Ok(()),
            // Other texts may be spoken first, so only the answer has a time limit.
            None if !speaking => return Err(LinkClosed("Riggy does not answer".into())),
            _ => {}
        }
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
        assert_eq!(parsed("riggy-mcp --help"), Ok(Invocation::McpHelp));
        assert_eq!(parsed("riggy mcp"), Ok(Invocation::Mcp));
        assert_eq!(parsed("riggy --help"), Ok(Invocation::Help));
        assert!(parsed("riggy dance").is_err());
    }

    #[test]
    fn say_joins_the_words_and_takes_a_language() {
        let said = |text: &str, language| {
            Ok(Invocation::Say {
                text: text.into(),
                language,
            })
        };
        assert_eq!(
            parsed("riggy say --language German Hallo Welt"),
            said("Hallo Welt", Language::German)
        );
        assert_eq!(parsed("riggy say Hello"), said("Hello", Language::English));
        assert!(parsed("riggy say").is_err());
        assert!(parsed("riggy say -l tlh Hi").is_err());
    }
}
