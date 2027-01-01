//! The tool `search`: finds web pages with several search engines.

use std::sync::atomic::{AtomicBool, Ordering};

use riggy_domain::messages::McpServer;
use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{Fault, Found, Period, Query, Work};
use riggy_services::search::search;
use serde_json::{Value, json};

use super::{Agent, Effect, Present, Tools, annotations, failed, text};

const SEARCHING: &str = include_str!("instructions/searching.md");
/// What the agent is to do when the search engines do not answer.
const UNANSWERED: &str = include_str!("instructions/unanswered.md");
/// What it is to do when the user's VPN could help.
const NEEDS_VPN: &str = include_str!("instructions/needs_vpn.md");
/// The longest excerpt of a page, in characters.
const EXCERPT: usize = 400;
/// The most authors that are named of a paper.
const AUTHORS: usize = 4;
/// The longest name of a journal, in characters: some authors write a whole reference there.
const JOURNAL: usize = 120;

pub struct Searching<'a> {
    agent: Agent<'a>,
    settings: &'a Present<'a>,
    engines: &'a dyn SearchEngines,
    /// Whether the user has switched it on, as the agent knows it.
    is_on: AtomicBool,
}

impl<'a> Searching<'a> {
    pub fn new(
        agent: Agent<'a>,
        settings: &'a Present<'a>,
        engines: &'a dyn SearchEngines,
    ) -> Self {
        let is_on = AtomicBool::new(settings().servers.searching);
        Self {
            agent,
            settings,
            engines,
            is_on,
        }
    }

    fn search(&self, arguments: &Value) -> Value {
        let settings = (self.settings)();
        if !settings.servers.searching {
            return failed("The user has switched searching off in Riggy's settings.");
        }
        let found = query(arguments).map_err(Fault::Asked).and_then(|query| {
            Ok((
                search(self.engines, &settings.search, &settings.vpn, &query)?,
                query,
            ))
        });
        match found {
            Ok((found, query)) => text(listed(&found, &query)),
            Err(Fault::Asked(reason)) => failed(reason),
            Err(Fault::Unanswered(reason)) => {
                failed(format!("{reason}\n\n{}", UNANSWERED.trim_end()))
            }
            Err(Fault::NeedsVpn(reason)) => failed(format!("{reason}\n\n{}", NEEDS_VPN.trim_end())),
        }
    }
}

impl Tools for Searching<'_> {
    const NAME: &'static str = McpServer::Searching.name();
    const TITLE: &'static str = "Riggy's search";
    const SIDE_BY_SIDE: bool = true;

    fn meet(&self, agent: &str) {
        self.agent.meet(agent);
    }

    fn instructions(&self) -> Option<String> {
        let is_on = (self.settings)().servers.searching;
        is_on.then(|| SEARCHING.trim_end().into())
    }

    fn tools(&self) -> (Vec<Value>, bool) {
        let is_on = (self.settings)().servers.searching;
        self.is_on.store(is_on, Ordering::Relaxed);
        (is_on.then(tool).into_iter().collect(), false)
    }

    fn call(&self, tool: &str, arguments: &Value) -> Option<Value> {
        (tool == "search").then(|| self.search(arguments))
    }

    fn adapt(&self) -> bool {
        let is_on = (self.settings)().servers.searching;
        self.is_on.swap(is_on, Ordering::Relaxed) != is_on
    }

    fn leave(&self) {
        self.agent.leave();
    }
}

fn tool() -> Value {
    json!({
        "name": "search",
        "description": "Search the web with several search engines at once. Use this and not your own web search. Returns up to 20 pages, each with its title, address and a short excerpt.",
        "inputSchema": {
            "type": "object",
            "properties": {
                "words": { "type": "string", "description": "What to search for." },
                "language": { "type": "string", "description": "Only pages in this language, as a code such as `de`. Without it, all languages." },
                "website": { "type": "string", "description": "Only pages of this website, for example `github.com`." },
                "period": { "type": "string", "enum": Period::ALL.map(Period::name), "description": "Only pages from the last day, week, month or year." },
                "scientific": { "type": "boolean", "description": "Only scientific papers and books, with authors, year, journal and DOI. Not together with `website` or `period`." },
                "through_vpn": { "type": "boolean", "description": "Ask search engines that block this computer through the user's VPN. Only after this tool has told you to ask the user for it and they have agreed." },
            },
            "required": ["words"],
        },
        "annotations": annotations(Effect::Nothing),
        // Agents that load tools only when needed would take their own one otherwise.
        "_meta": { "anthropic/alwaysLoad": true },
    })
}

/// What the agent searches for, or what is wrong with it.
fn query(arguments: &Value) -> Result<Query, String> {
    let given = |name: &str| {
        let value = arguments[name].as_str().map(str::trim);
        value.filter(|value| !value.is_empty())
    };
    let period = given("period").map(|name| {
        Period::named(name).ok_or_else(|| {
            let names = Period::ALL.map(Period::name).join(", ");
            format!("There is no period {name:?}, only {names}.")
        })
    });
    Ok(Query {
        words: given("words").unwrap_or_default().into(),
        language: given("language").map(Into::into),
        website: given("website").map(Into::into),
        period: period.transpose()?,
        scientific: arguments["scientific"] == true,
        through_vpn: arguments["through_vpn"] == true,
    })
}

/// The pages as an agent or the user reads them.
pub fn listed(found: &Found, query: &Query) -> String {
    if found.hits.is_empty() {
        return format!("Nothing found for \"{}\".", query.words);
    }
    let hits = found.hits.iter().enumerate().map(|(number, hit)| {
        let mut lines = vec![format!("{}. {}", number + 1, hit.title), hit.url.clone()];
        let date = match &hit.work {
            Some(work) => {
                lines.extend(described(work, hit.date.as_deref()));
                lines.extend(work.pdf.iter().map(|pdf| format!("PDF: {pdf}")));
                &None
            }
            None => &hit.date,
        };
        let excerpt: String = hit.excerpt.chars().take(EXCERPT).collect();
        match (date, excerpt.is_empty()) {
            (Some(date), true) => lines.push(date.clone()),
            (Some(date), false) => lines.push(format!("{date}: {excerpt}")),
            (None, false) => lines.push(excerpt),
            (None, true) => {}
        }
        lines.join("\n   ")
    });
    hits.collect::<Vec<_>>().join("\n\n")
}

/// Who has written a paper or a book, when and where, in one line.
fn described(work: &Work, date: Option<&str>) -> Option<String> {
    let mut parts = Vec::new();
    match work.authors.as_slice() {
        [] => {}
        few if few.len() <= AUTHORS => parts.push(few.join(", ")),
        many => parts.push(format!("{} and others", many[..AUTHORS].join(", "))),
    }
    parts.extend(date.and_then(|date| date.get(..4)).map(Into::into));
    let journal = work.journal.as_ref();
    parts.extend(journal.map(|journal| journal.chars().take(JOURNAL).collect()));
    parts.extend(work.kind.clone());
    parts.extend(work.doi.as_ref().map(|doi| format!("DOI {doi}")));
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The help of `riggy mcp search`.
pub fn help() -> String {
    format!(
        "riggy mcp search: MCP server (stdio) with the tool `search(words, language?, website?, period?, scientific?, through_vpn?)`, which finds web pages with several search engines.\n\nUsage: riggy mcp search [--help]\n\n# Instructions for the agent\n\n{SEARCHING}"
    )
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use riggy_domain::agent::AgentId;
    use riggy_domain::search::{AskFailure, Hit, Silent};
    use riggy_domain::settings::Settings;
    use riggy_domain::vpn::Way;

    use super::super::fakes::{FakeEvents, SEEN_AT_FIRST, conversation};
    use super::super::{Changes, serve};
    use super::*;

    /// Finds one page for everything.
    #[derive(Default)]
    struct OnePage(Mutex<Vec<Query>>);

    impl SearchEngines for OnePage {
        fn ask(&self, query: &Query, _: &[&str], _: Way<'_>) -> Result<Found, AskFailure> {
            self.0.lock().unwrap().push(query.clone());
            let hit = Hit {
                title: "Riggy".into(),
                url: "https://example.org/riggy".into(),
                excerpt: "A small drone.".into(),
                date: Some("2026-12-31".into()),
                work: None,
            };
            Ok(Found {
                hits: vec![hit],
                silent: Vec::new(),
            })
        }
    }

    fn answers(is_on: bool, engines: &OnePage, calls: &[Value]) -> Vec<Value> {
        let settings = || {
            let mut settings = Settings::default();
            settings.servers.searching = is_on;
            settings
        };
        let events = FakeEvents::default();
        let searching = Searching::new(
            Agent::new(&events, AgentId(1), Vec::new()),
            &settings,
            engines,
        );
        let mut lines = vec![
            json!({ "id": 0, "method": "initialize", "params": {} }),
            json!({ "id": 1, "method": "tools/list" }),
        ];
        lines.extend(calls.iter().map(|arguments| {
            let params = json!({ "name": "search", "arguments": arguments });
            json!({ "id": 2, "method": "tools/call", "params": params })
        }));
        conversation(&lines, true, |input, output| {
            serve(&searching, &Changes::default(), input, output).unwrap();
        })
    }

    #[test]
    fn an_agent_finds_pages() {
        let engines = OnePage::default();
        let call = json!({ "words": "riggy drone", "language": "de", "period": "week" });
        let answers = answers(
            true,
            &engines,
            &[call, json!({ "words": "a", "period": "age" })],
        );
        let instructions = answers[0]["result"]["instructions"].as_str().unwrap();
        let first = instructions.split("\n\n").next().unwrap();
        assert!(first.chars().count() <= SEEN_AT_FIRST);
        let tool = &answers[1]["result"]["tools"][0];
        assert_eq!(tool["name"], "search");
        assert_eq!(tool["annotations"]["readOnlyHint"], true);
        assert_eq!(
            answers[2]["result"]["content"][0]["text"],
            "1. Riggy\n   https://example.org/riggy\n   2026-12-31: A small drone."
        );
        let asked = engines.0.lock().unwrap();
        assert_eq!(asked[0].language.as_deref(), Some("de"));
        assert_eq!(asked[0].period, Some(Period::Week));
        assert_eq!(answers[3]["result"]["isError"], true);
    }

    #[test]
    fn a_paper_is_listed_with_its_authors_and_doi() {
        let work = Work {
            authors: ["A", "B", "C", "D", "E"].map(Into::into).into(),
            journal: Some("Statistics".into()),
            doi: Some("10.1/x".into()),
            pdf: Some("https://example.org/x.pdf".into()),
            ..Work::default()
        };
        let hit = Hit {
            title: "MMCTest".into(),
            url: "https://doi.org/10.1/x".into(),
            excerpt: "Tests.".into(),
            date: Some("2014-04-01".into()),
            work: Some(work),
        };
        let found = Found {
            hits: vec![hit],
            silent: Vec::new(),
        };
        assert_eq!(
            listed(&found, &Query::default()),
            "1. MMCTest\n   https://doi.org/10.1/x\n   A, B, C, D and others · 2014 · Statistics · DOI 10.1/x\n   PDF: https://example.org/x.pdf\n   Tests."
        );
    }

    /// Does not answer.
    struct Silence;

    impl SearchEngines for Silence {
        fn ask(&self, _: &Query, _: &[&str], _: Way<'_>) -> Result<Found, AskFailure> {
            Err(AskFailure::Other("it does not start".into()))
        }
    }

    #[test]
    fn an_agent_asks_the_user_before_it_searches_in_another_way() {
        let events = FakeEvents::default();
        let settings = || {
            let mut settings = Settings::default();
            settings.servers.searching = true;
            settings
        };
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let searching = Searching::new(agent, &settings, &Silence);
        let told = |arguments: Value| {
            let result = searching.search(&arguments);
            assert_eq!(result["isError"], true);
            result["content"][0]["text"].as_str().unwrap().to_owned()
        };
        let silent = told(json!({ "words": "riggy" }));
        assert!(silent.contains("it does not start"));
        assert!(silent.ends_with(UNANSWERED.trim_end()));
        assert!(!told(json!({ "words": "" })).contains(UNANSWERED.trim_end()));
    }

    /// Blocks this computer, but not the VPN.
    struct Blocking;

    impl SearchEngines for Blocking {
        fn ask(&self, query: &Query, _: &[&str], way: Way<'_>) -> Result<Found, AskFailure> {
            if way != Way::Direct {
                return OnePage::default().ask(query, &[], way);
            }
            let duckduckgo = Silent {
                engine: "duckduckgo".into(),
                reason: "CAPTCHA".into(),
            };
            Ok(Found {
                silent: vec![duckduckgo],
                ..Found::default()
            })
        }
    }

    #[test]
    fn an_agent_asks_the_user_before_it_uses_their_vpn() {
        let events = FakeEvents::default();
        let settings = || {
            let mut settings = Settings::default();
            settings.servers.searching = true;
            settings.vpn.files = vec!["proton.conf".into()];
            settings
        };
        let agent = Agent::new(&events, AgentId(1), Vec::new());
        let searching = Searching::new(agent, &settings, &Blocking);
        let answer = |arguments: Value| {
            let result = searching.search(&arguments);
            result["content"][0]["text"].as_str().unwrap().to_owned()
        };
        let asking = answer(json!({ "words": "riggy" }));
        assert!(asking.contains("DuckDuckGo (CAPTCHA)"));
        assert!(asking.ends_with(NEEDS_VPN.trim_end()));
        let found = answer(json!({ "words": "riggy", "through_vpn": true }));
        assert!(found.starts_with("1. Riggy"));
    }

    #[test]
    fn a_search_that_is_switched_off_asks_nobody() {
        let engines = OnePage::default();
        let answers = answers(false, &engines, &[json!({ "words": "riggy" })]);
        assert!(answers[0]["result"]["instructions"].is_null());
        assert_eq!(answers[1]["result"]["tools"], json!([]));
        assert_eq!(answers[2]["result"]["isError"], true);
        assert!(engines.0.lock().unwrap().is_empty());
    }
}
