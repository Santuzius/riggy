//! The command line of `riggy`.

use std::io::Read;
use std::time::{Duration, Instant};

use riggy_domain::agent::AgentState;
use riggy_domain::agent_programs::{AgentProgram, HOLD_CODEX};
use riggy_domain::language::Language;
use riggy_domain::messages::{Event, McpServer, Request};
use riggy_domain::ports::{CoreLink, LinkClosed};
use riggy_domain::search::Query;
use serde_json::{Value, json};

pub const USAGE: &str = r#"Usage:
  riggy                                start Riggy
  riggy --asleep                       the same, but Riggy sleeps until the user or an agent wakes it
  riggy say "TEXT" [in LANGUAGE]       speak TEXT and wait until it has been played, for example: riggy say "Hallo" in German (without LANGUAGE in English)
  riggy say [--language CODE] TEXT     the same with the code of the language (en, de, ...)
  riggy repeat                         say again what an agent has said last, and show its state again
  riggy settings                       open the settings
  riggy browse [URL]                   bring the browser of the agents to the front, with URL in a new tab if given
  riggy search "WORDS" [in LANGUAGE]   search the web and print what was found, for example: riggy search "Wärmepumpe" in German
  riggy search scientific "WORDS"      search for papers and books only
  riggy search "WORDS" through VPN     ask search engines that block this computer through the VPN from the settings
  riggy show STATE                     show Riggy as it is while an agent is at STATE (working, waiting, question, plan or done) or while it is idle, until an agent speaks again
  riggy "AGENT" appear                 wake and show the Riggy of Claude Code, Codex, OpenCode or Antigravity
  riggy "AGENT" show up                the same as appear
  riggy "AGENT" show STATE             show that Riggy in STATE or idle until its agent speaks
  riggy ["AGENT"] show speaking ["TEXT"] [in LANGUAGE]
                                       the same as say, with a text of its own if there is none
  riggy "AGENT" say "TEXT" [in LANGUAGE]
                                       wake and show that Riggy and speak with its voice
  riggy "AGENT" repeat                 say again what this agent has said last, and show its state again
  riggy wait for reports as "AGENT"    wait until a task that this agent has handed to another one has ended, and print the report, for example: riggy wait for reports as "Claude Code"
  riggy wait for tasks as "AGENT"      wait until this agent, which works for another one, has to ask for its next task
  riggy mcp                            MCP server (stdio) for an AI agent, with the voice
  riggy mcp --help                     what this server tells the agent
  riggy mcp browser                    MCP server (stdio) for reading, using and showing web pages
  riggy mcp browser --help             what that one tells the agent
  riggy mcp search                     MCP server (stdio) for finding web pages
  riggy mcp search --help              what that one tells the agent
  riggy mcp library                    MCP server (stdio) that hands the user's skills to an agent
  riggy mcp library --help             what that one tells the agent
  riggy mcp agents                     MCP server (stdio) with which agents hand work to each other
  riggy mcp agents --help              what that one tells the agent
  riggy mcp desktop                    MCP server (stdio) for programs with windows, on a desktop that nobody sees
  riggy mcp desktop --help             what that one tells the agent"#;

/// How long to wait for the core at a time.
const PATIENCE: Duration = Duration::from_secs(5);

/// How long a search may take, with the start of the program behind it.
const SEARCH: Duration = Duration::from_secs(90);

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
    Search(Query),
    /// Riggy asks this of itself, so users are not told about it: other programs get quieter by the shares that come in as lines, until the input ends.
    Dim,
    /// This too: the browser of the agents, described by the input, closes when nobody needs it any more.
    WatchBrowser,
    /// Codex asks this at the end of each turn: whether it has to go on because there is a task for it.
    HoldCodex,
    Mcp(McpServer),
    McpHelp(McpServer),
    Say {
        agent: Option<AgentProgram>,
        text: String,
        language: Language,
    },
    /// What this agent has said last, or any, once more.
    Repeat(Option<AgentProgram>),
    Show {
        agent: Option<AgentProgram>,
        state: Option<AgentState>,
    },
    Appear(AgentProgram),
    /// Until a task that the agent with this name has handed out has ended.
    WaitForReports(String),
    /// Until the employee with this name has to ask for its next task.
    WaitForTasks(String),
    Help,
}

/// Every MCP server with the word that chooses it after `riggy mcp`, and the name under which the program is this server too, for entries of agents made before 0.14; the later ones have none. The main server needs no word.
const MCP_SERVERS: [(McpServer, Option<&str>, Option<&str>); 6] = [
    (McpServer::Speaking, None, Some("riggy-mcp")),
    (McpServer::Browsing, Some("browser"), Some("riggy-browser")),
    (McpServer::Searching, Some("search"), None),
    (McpServer::Library, Some("library"), None),
    (McpServer::Delegating, Some("agents"), None),
    (McpServer::Desktop, Some("desktop"), None),
];

fn server_with_word(word: Option<&str>) -> Option<McpServer> {
    let mut servers = MCP_SERVERS.into_iter();
    servers.find_map(|(server, own, _)| (own == word).then_some(server))
}

fn server_with_name(program: &str) -> Option<McpServer> {
    let mut servers = MCP_SERVERS.into_iter();
    servers.find_map(|(server, _, name)| (name == Some(program)).then_some(server))
}

/// The invocation that `args` ask for, the first being the name the program was started with: it can be that of an MCP server.
pub fn invocation(args: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.into_iter().peekable();
    let program = args.next().unwrap_or_default();
    let mut server = program.rsplit('/').next().and_then(server_with_name);
    if server.is_none() && args.next_if(|arg| arg == "mcp").is_some() {
        let word = args.next_if(|arg| server_with_word(Some(arg)).is_some());
        server = server_with_word(word.as_deref());
    }
    if let Some(server) = server {
        return match args.next().as_deref() {
            None => Ok(Invocation::Mcp(server)),
            Some("help" | "--help" | "-h") => Ok(Invocation::McpHelp(server)),
            Some(other) => Err(format!("unknown command {other:?}")),
        };
    }
    let first = args.next();
    let mut agent = first.as_deref().and_then(AgentProgram::named);
    if first
        .as_deref()
        .is_some_and(|word| word.eq_ignore_ascii_case("claude"))
        && let Some(code) = args.next_if(|word| word.eq_ignore_ascii_case("code"))
    {
        agent = AgentProgram::named(&format!("claude {code}"));
    }
    if let Some(agent) = agent {
        return match args.next().as_deref() {
            Some("show") if args.next_if(|word| word == "up").is_some() => appear(agent, args),
            Some("appear") => appear(agent, args),
            Some("show") => show(args, Some(agent)),
            Some("say") => say(args, None, Some(agent)),
            Some("repeat") => repeated(args, Some(agent)),
            _ => Err(format!(
                "after {}, use appear, show, say or repeat",
                agent.name()
            )),
        };
    }
    match first.as_deref() {
        None => Ok(Invocation::Core { asleep: false }),
        Some("--asleep") => Ok(Invocation::Core { asleep: true }),
        Some("help" | "--help" | "-h") => Ok(Invocation::Help),
        Some("settings") => Ok(Invocation::Settings),
        Some("browse") => browse(args),
        Some("search") => search(args),
        Some("dim") => Ok(Invocation::Dim),
        Some("watch-browser") => Ok(Invocation::WatchBrowser),
        Some(HOLD_CODEX) => Ok(Invocation::HoldCodex),
        Some("say") => say(args, None, None),
        Some("repeat") => repeated(args, None),
        Some("show") => show(args, None),
        Some("wait") => wait(args),
        Some(other) => Err(format!("unknown command {other:?}")),
    }
}

fn repeated(
    mut args: impl Iterator<Item = String>,
    agent: Option<AgentProgram>,
) -> Result<Invocation, String> {
    match args.next() {
        None => Ok(Invocation::Repeat(agent)),
        Some(more) => Err(format!("{more:?} is too much: repeat takes nothing")),
    }
}

fn browse(mut args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    match (args.next(), args.next()) {
        (Some(option), _) if option.starts_with('-') => Err(format!("unknown option {option:?}")),
        (url, None) => Ok(Invocation::Browse(url)),
        (_, Some(more)) => Err(format!("{more:?} is too much: browse takes one address")),
    }
}

fn search(args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    let mut words: Vec<_> = args.collect();
    // Alone it is a word like any other.
    let scientific = words.len() > 1 && words[0] == "scientific";
    if scientific {
        words.remove(0);
    }
    let through_vpn = matches!(words.as_slice(), [.., through, vpn] if through == "through" && vpn.eq_ignore_ascii_case("vpn"));
    if through_vpn {
        words.truncate(words.len() - 2);
    }
    let language = language_at_the_end(&words);
    if language.is_some() {
        words.truncate(words.len() - 2);
    }
    if words.iter().all(|word| word.trim().is_empty()) {
        return Err("search needs words".into());
    }
    Ok(Invocation::Search(Query {
        words: words.join(" "),
        language: language.map(|language| language.code().into()),
        scientific,
        through_vpn,
        ..Query::default()
    }))
}

fn wait(mut args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    const NEEDS: &str =
        "wait needs \"for reports as\" or \"for tasks as\" and the name of an agent";
    if args.next().as_deref() != Some("for") {
        return Err(NEEDS.into());
    }
    let wish = args.collect::<Vec<_>>().join(" ");
    // Employees have names of their own, such as "Codex 2".
    if let Some(employee) = wish.strip_prefix("tasks as ") {
        return Ok(Invocation::WaitForTasks(employee.into()));
    }
    let agent = wish.strip_prefix("reports as ").ok_or(NEEDS)?;
    let known = AgentProgram::named(agent).ok_or_else(|| {
        let names = AgentProgram::ALL.map(AgentProgram::name).join(", ");
        format!("no agent is called {agent:?}. There are: {names}")
    })?;
    Ok(Invocation::WaitForReports(known.name().into()))
}

fn appear(
    agent: AgentProgram,
    mut args: impl Iterator<Item = String>,
) -> Result<Invocation, String> {
    match args.next() {
        None => Ok(Invocation::Appear(agent)),
        Some(more) => Err(format!(
            "{more:?} is too much: appear and show up take nothing"
        )),
    }
}

fn show(
    mut args: impl Iterator<Item = String>,
    agent: Option<AgentProgram>,
) -> Result<Invocation, String> {
    const EXAMPLE: &str = "Hello, I'm Riggy.";
    let state = match args.next().as_deref() {
        Some("speaking") => return say(args, Some(EXAMPLE), agent),
        Some("idle") => None,
        Some(state) => Some(state.parse()?),
        None => return Err("show needs a state".into()),
    };
    match args.next() {
        None => Ok(Invocation::Show { agent, state }),
        Some(more) => Err(format!("{more:?} is too much: only speaking takes a text")),
    }
}

fn say(
    mut args: impl Iterator<Item = String>,
    otherwise: Option<&str>,
    agent: Option<AgentProgram>,
) -> Result<Invocation, String> {
    let mut language = None;
    let mut words = Vec::new();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--language" | "-l" => {
                let code = args.next().ok_or("--language needs a value")?;
                language = Some(code.parse()?);
            }
            _ => words.push(arg),
        }
    }
    // With the option everything else is text.
    if language.is_none() {
        language = language_at_the_end(&words);
        if language.is_some() {
            words.truncate(words.len() - 2);
        }
    }
    let language = language.unwrap_or(Language::English);
    let mut text = words.join(" ");
    if text.trim().is_empty() {
        text = otherwise.ok_or("say needs a text")?.into();
    }
    Ok(Invocation::Say {
        agent,
        text,
        language,
    })
}

/// The language that the last two words name, as in "in German". Codes do not count, because "in it" is no language.
fn language_at_the_end(words: &[String]) -> Option<Language> {
    let [.., word, name] = words else {
        return None;
    };
    let mut languages = Language::ALL.into_iter();
    languages.find(|language| word == "in" && language.name().eq_ignore_ascii_case(name))
}

/// Has the core speak and returns once the text has been played.
pub fn speak(link: &mut dyn CoreLink, text: String, language: Language) -> Result<(), LinkClosed> {
    link.send(&Request::Say { text, language })?;
    listen(link)
}

/// Calls this Riggy and waits for it to speak the text.
pub fn speak_as(
    link: &mut dyn CoreLink,
    agent: AgentProgram,
    text: String,
    language: Language,
) -> Result<(), LinkClosed> {
    link.send(&Request::SayAs {
        agent,
        text,
        language,
    })?;
    listen(link)
}

/// Has the core say again what this agent has said last, or any, and returns once it has been played.
pub fn repeat(link: &mut dyn CoreLink, agent: Option<AgentProgram>) -> Result<(), LinkClosed> {
    link.send(&Request::Repeat(agent))?;
    listen(link)
}

/// Waits until the text that was asked for has been played.
fn listen(link: &mut dyn CoreLink) -> Result<(), LinkClosed> {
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

/// What the agent has to know that waits with this request, as soon as there is something.
pub fn news(link: &mut dyn CoreLink, request: &Request) -> Result<String, LinkClosed> {
    link.send(request)?;
    loop {
        // It may take hours. If Riggy quits, the link closes.
        if let Some(Event::News(news)) = link.event(PATIENCE)? {
            return Ok(news);
        }
    }
}

/// What Codex has to read after it has described the end of a turn in `input`: nothing, or that it has to go on. Returns as soon as that is clear, which may take a day.
pub fn held(
    link: &mut dyn CoreLink,
    input: impl Read,
) -> Result<Option<Value>, Box<dyn std::error::Error>> {
    let turn: Value = serde_json::from_reader(input)?;
    let thread = turn["session_id"].as_str().ok_or("no session_id")?;
    let news = news(link, &Request::HoldCodex(thread.into()))?;
    Ok((!news.is_empty()).then(|| json!({ "decision": "block", "reason": news })))
}

/// What the search engines have found, as the user reads it.
pub fn found(link: &mut dyn CoreLink, query: Query) -> Result<String, LinkClosed> {
    link.send(&Request::Search(query))?;
    let until = Instant::now() + SEARCH;
    while Instant::now() < until {
        match link.event(PATIENCE)? {
            Some(Event::Found(pages)) => return Ok(pages),
            Some(Event::Trouble(reason)) => return Err(LinkClosed(reason)),
            _ => {}
        }
    }
    Err(LinkClosed("Riggy does not answer".into()))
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
pub fn try_out(link: &mut dyn CoreLink, request: Request) -> Result<(), LinkClosed> {
    link.send(&request)?;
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
            (McpServer::Speaking, Some("riggy-mcp"), "riggy mcp"),
            (
                McpServer::Browsing,
                Some("riggy-browser"),
                "riggy mcp browser",
            ),
            (McpServer::Searching, None, "riggy mcp search"),
            (McpServer::Library, None, "riggy mcp library"),
            (McpServer::Delegating, None, "riggy mcp agents"),
            (McpServer::Desktop, None, "riggy mcp desktop"),
        ] {
            assert!(USAGE.contains(&format!("\n  {command} --help ")));
            let old = name.map(|name| format!("/usr/bin/{name}"));
            for line in old.into_iter().chain([command.into()]) {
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
    fn wait_takes_the_name_of_an_agent() {
        let claude = Ok(Invocation::WaitForReports("Claude Code".into()));
        assert_eq!(parsed("riggy wait for reports as claude code"), claude);
        let quoted = ["riggy", "wait", "for", "reports", "as", "Claude Code"].map(str::to_owned);
        assert_eq!(invocation(quoted), claude);
        let second = ["riggy", "wait", "for", "tasks", "as", "Codex 2"].map(str::to_owned);
        let tasks = Ok(Invocation::WaitForTasks("Codex 2".into()));
        assert_eq!(invocation(second), tasks);
        for wrong in [
            "riggy wait",
            "riggy wait for tasks",
            "riggy wait Codex",
            "riggy wait for",
            "riggy wait for Codex",
            "riggy wait for reports",
            "riggy wait for reports as me",
        ] {
            assert!(parsed(wrong).is_err());
        }
    }

    #[test]
    fn search_takes_words_and_a_language() {
        let searched = |line: &str| match parsed(line) {
            Ok(Invocation::Search(query)) => (query.words, query.language),
            other => panic!("{other:?}"),
        };
        assert_eq!(
            searched("riggy search heat pump"),
            ("heat pump".into(), None)
        );
        assert_eq!(
            searched("riggy search Wärmepumpe in German"),
            ("Wärmepumpe".into(), Some("de".into()))
        );
        let Ok(Invocation::Search(query)) = parsed("riggy search heat pump in German through VPN")
        else {
            panic!("it is a search");
        };
        assert!(query.through_vpn);
        assert_eq!(
            (query.words.as_str(), query.language.as_deref()),
            ("heat pump", Some("de"))
        );
        let Ok(Invocation::Search(query)) = parsed("riggy search scientific heat pump in German")
        else {
            panic!("it is a search");
        };
        assert!(query.scientific);
        assert_eq!(query.words, "heat pump");
        assert!(parsed("riggy search through VPN").is_err());
        assert!(parsed("riggy search").is_err());
        assert!(parsed("riggy search in German").is_err());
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
                agent: None,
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
    fn the_language_can_follow_the_text() {
        let said = |args: &[&str]| {
            let args = ["riggy"].iter().chain(args).map(|arg| arg.to_string());
            match invocation(args) {
                Ok(Invocation::Say {
                    agent: None,
                    text,
                    language,
                }) => (text, language),
                other => panic!("{other:?}"),
            }
        };
        let expected = |text: &str, language| (text.to_string(), language);
        let (english, german) = (Language::English, Language::German);
        assert_eq!(
            said(&["say", "Hallo", "in", "German"]),
            expected("Hallo", german)
        );
        assert_eq!(
            said(&["say", "Hallo", "Welt", "in", "german"]),
            expected("Hallo Welt", german)
        );
        assert_eq!(
            said(&["show", "speaking", "Hallo", "in", "German"]),
            expected("Hallo", german)
        );
        assert_eq!(said(&["show", "speaking", "in", "German"]).1, german);
        // These are texts to the end.
        for text in ["Say it in German", "in German"] {
            assert_eq!(said(&["say", text]), expected(text, english));
        }
        for text in ["I live in Berlin", "I believe in it"] {
            let words: Vec<_> = ["say"].into_iter().chain(text.split(' ')).collect();
            assert_eq!(said(&words), expected(text, english));
        }
        let words = ["say", "-l", "en", "Say", "it", "in", "German"];
        assert_eq!(said(&words), expected("Say it in German", english));
        assert!(parsed("riggy say in German").is_err());
    }

    #[test]
    fn a_name_chooses_whose_riggy_to_call() {
        for agent in AgentProgram::ALL {
            let name = agent.name().to_ascii_uppercase();
            for parts in [vec![name.as_str()], name.split(' ').collect()] {
                let call = |words: &[&str]| {
                    invocation(
                        ["riggy"]
                            .into_iter()
                            .chain(parts.iter().copied())
                            .chain(words.iter().copied())
                            .map(str::to_owned),
                    )
                };
                assert_eq!(call(&["appear"]), Ok(Invocation::Appear(agent)));
                assert_eq!(call(&["show", "up"]), Ok(Invocation::Appear(agent)));
                assert_eq!(
                    call(&["show", "idle"]),
                    Ok(Invocation::Show {
                        agent: Some(agent),
                        state: None
                    })
                );
                for state in AgentState::ALL {
                    assert_eq!(
                        call(&["show", &state.to_string()]),
                        Ok(Invocation::Show {
                            agent: Some(agent),
                            state: Some(state)
                        })
                    );
                }
                assert_eq!(call(&["repeat"]), Ok(Invocation::Repeat(Some(agent))));
                let say = Ok(Invocation::Say {
                    agent: Some(agent),
                    text: "Hallo".into(),
                    language: Language::German,
                });
                assert_eq!(call(&["say", "Hallo", "in", "German"]), say);
                assert_eq!(call(&["show", "speaking", "Hallo", "in", "German"]), say);
                assert!(
                    matches!(call(&["show", "speaking"]), Ok(Invocation::Say { agent: Some(chosen), .. }) if chosen == agent)
                );
                for wrong in [
                    &[][..],
                    &["repeat", "twice"],
                    &["appear", "now"],
                    &["show", "up", "now"],
                ] {
                    assert!(call(wrong).is_err());
                }
            }
        }
        assert!(parsed("riggy claude show idle").is_err());
    }

    #[test]
    fn repeat_takes_nothing_else() {
        assert_eq!(parsed("riggy repeat"), Ok(Invocation::Repeat(None)));
        assert!(parsed("riggy repeat twice").is_err());
    }

    #[test]
    fn show_takes_every_state_and_speaks_with_or_without_a_text() {
        assert_eq!(
            parsed("riggy show idle"),
            Ok(Invocation::Show {
                agent: None,
                state: None
            })
        );
        for state in AgentState::ALL {
            let line = format!("riggy show {state}");
            assert_eq!(
                parsed(&line),
                Ok(Invocation::Show {
                    agent: None,
                    state: Some(state)
                })
            );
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
