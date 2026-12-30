//! The command line of `riggy`.

use std::time::Duration;

use riggy_domain::agent::AgentState;
use riggy_domain::language::Language;
use riggy_domain::messages::{Event, Request};
use riggy_domain::ports::{CoreLink, LinkClosed};

pub const USAGE: &str = "\
Usage:
  riggy                                start Riggy
  riggy --asleep                       the same, but Riggy sleeps until the user or an agent wakes it
  riggy say [--language CODE] TEXT     speak TEXT and wait until it has been played (CODE: en, de, ...; default en)
  riggy settings                       open the settings
  riggy browse [URL]                   bring the browser of the agents to the front, with URL in a new tab if given
  riggy show STATE                     show Riggy as it is while an agent is at STATE (working, waiting, question, plan or done) or while it is idle, until an agent speaks again
  riggy show speaking [--language CODE] [TEXT]
                                       the same as say, with a text of its own if there is none
  riggy mcp                            MCP server (stdio) for an AI agent, also available as riggy-mcp
  riggy mcp --help                     what the MCP server tells the agent
  riggy mcp browser                    MCP server (stdio) for reading, using and showing web pages, also available as riggy-browser
  riggy mcp browser --help             what that one tells the agent";

/// How long to wait for the core at a time.
const PATIENCE: Duration = Duration::from_secs(5);

/// What the command line asks for.
#[derive(Debug, PartialEq, Eq)]
pub enum Invocation {
    Core {
        /// Riggy waits until something wakes it.
        asleep: bool,
    },
    Settings,
    /// The browser of the agents, with this address in a new tab.
    Browse(Option<String>),
    /// Riggy asks this of itself, so users are not told about it: other programs get quieter by the shares that come in as lines, until the input ends.
    Dim,
    Mcp(Server),
    McpHelp(Server),
    Say {
        text: String,
        language: Language,
    },
    Show(Option<AgentState>),
    Help,
}

/// The MCP servers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Server {
    Speaking,
    Browsing,
}

/// The invocation that `args` ask for, the first being the name the program was started with: as `riggy-mcp` or `riggy-browser` it is one of the MCP servers.
pub fn invocation(args: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.into_iter().peekable();
    let program = args.next().unwrap_or_default();
    let server = match program.rsplit('/').next() {
        Some("riggy-mcp") => Some(Server::Speaking),
        Some("riggy-browser") => Some(Server::Browsing),
        _ if args.next_if(|arg| arg == "mcp").is_some() => {
            Some(match args.next_if(|arg| arg == "browser") {
                Some(_) => Server::Browsing,
                None => Server::Speaking,
            })
        }
        _ => None,
    };
    if let Some(server) = server {
        return match args.next().as_deref() {
            None => Ok(Invocation::Mcp(server)),
            Some("help" | "--help" | "-h") => Ok(Invocation::McpHelp(server)),
            Some(other) => Err(format!("unknown command {other:?}")),
        };
    }
    match args.next().as_deref() {
        None => Ok(Invocation::Core { asleep: false }),
        Some("--asleep") => Ok(Invocation::Core { asleep: true }),
        Some("help" | "--help" | "-h") => Ok(Invocation::Help),
        Some("settings") => Ok(Invocation::Settings),
        Some("browse") => browse(args),
        Some("dim") => Ok(Invocation::Dim),
        Some("say") => say(args, None),
        Some("show") => show(args),
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

fn browse(mut args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    match (args.next(), args.next()) {
        (Some(option), _) if option.starts_with('-') => Err(format!("unknown option {option:?}")),
        (url, None) => Ok(Invocation::Browse(url)),
        (_, Some(more)) => Err(format!("{more:?} is too much: browse takes one address")),
    }
}

fn show(mut args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    const EXAMPLE: &str = "Hello, I'm Riggy.";
    let state = match args.next().as_deref() {
        Some("speaking") => return say(args, Some(EXAMPLE)),
        Some("idle") => None,
        Some(state) => Some(state.parse()?),
        None => return Err("show needs a state".into()),
    };
    match args.next() {
        None => Ok(Invocation::Show(state)),
        Some(more) => Err(format!("{more:?} is too much: only speaking takes a text")),
    }
}

fn say(
    mut args: impl Iterator<Item = String>,
    otherwise: Option<&str>,
) -> Result<Invocation, String> {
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
    let mut text = words.join(" ");
    if text.trim().is_empty() {
        text = otherwise.ok_or("say needs a text")?.into();
    }
    Ok(Invocation::Say { text, language })
}

/// Has the core speak `text` and returns once it has been played.
pub fn speak(link: &mut dyn CoreLink, text: String, language: Language) -> Result<(), LinkClosed> {
    link.send(&Request::Say { text, language })?;
    let mut speaking = false;
    loop {
        match link.event(PATIENCE)? {
            Some(Event::Saying) => speaking = true,
            Some(Event::Trouble(reason)) => return Err(LinkClosed(reason)),
            Some(Event::Played) => return Ok(()),
            // Other texts may be spoken first, so only the answer has a time limit.
            None if !speaking => return Err(LinkClosed("Riggy does not answer".into())),
            _ => {}
        }
    }
}

/// Has the core open the settings.
pub fn open_settings(link: &mut dyn CoreLink) -> Result<(), LinkClosed> {
    link.send(&Request::OpenSettings)?;
    match link.event(PATIENCE)? {
        Some(Event::OpenSettings) => Ok(()),
        _ => Err(LinkClosed("Riggy does not answer".into())),
    }
}

/// Has the core show Riggy in this state, or idle.
pub fn try_out(link: &mut dyn CoreLink, state: Option<AgentState>) -> Result<(), LinkClosed> {
    link.send(&Request::Try(state))?;
    match link.event(PATIENCE)? {
        Some(Event::Trying) => Ok(()),
        _ => Err(LinkClosed("Riggy does not answer".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parsed(line: &str) -> Result<Invocation, String> {
        invocation(line.split(' ').map(str::to_owned))
    }

    #[test]
    fn the_name_of_the_program_or_a_command_chooses_the_mcp_server() {
        assert_eq!(
            parsed("/usr/bin/riggy"),
            Ok(Invocation::Core { asleep: false })
        );
        assert_eq!(
            parsed("riggy --asleep"),
            Ok(Invocation::Core { asleep: true })
        );
        for (server, name, command) in [
            (Server::Speaking, "riggy-mcp", "riggy mcp"),
            (Server::Browsing, "riggy-browser", "riggy mcp browser"),
        ] {
            for line in [format!("/usr/bin/{name}"), command.into()] {
                assert_eq!(parsed(&line), Ok(Invocation::Mcp(server)));
                let help = format!("{line} --help");
                assert_eq!(parsed(&help), Ok(Invocation::McpHelp(server)));
            }
        }
        assert!(parsed("riggy mcp dance").is_err());
        assert_eq!(parsed("riggy --help"), Ok(Invocation::Help));
        assert!(parsed("riggy dance").is_err());
    }

    #[test]
    fn browse_takes_one_address_or_none() {
        assert_eq!(parsed("riggy browse"), Ok(Invocation::Browse(None)));
        assert_eq!(
            parsed("riggy browse example.org"),
            Ok(Invocation::Browse(Some("example.org".into())))
        );
        assert!(parsed("riggy browse a.org b.org").is_err());
        assert!(parsed("riggy browse --help").is_err());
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

    #[test]
    fn show_takes_every_state_and_speaks_with_or_without_a_text() {
        assert_eq!(parsed("riggy show idle"), Ok(Invocation::Show(None)));
        for state in AgentState::ALL {
            let line = format!("riggy show {state}");
            assert_eq!(parsed(&line), Ok(Invocation::Show(Some(state))));
        }
        assert_eq!(parsed("riggy show speaking Hi"), parsed("riggy say Hi"));
        assert!(matches!(
            parsed("riggy show speaking"),
            Ok(Invocation::Say { .. })
        ));
        for wrong in ["riggy show", "riggy show dance", "riggy show done Hi"] {
            assert!(parsed(wrong).is_err(), "{wrong}");
        }
    }
}
