//! Searching the web: what an agent asks for, which search engines get it, and what comes back.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// A search engine that Riggy can ask.
#[derive(Debug, PartialEq, Eq)]
pub struct Engine {
    /// As people know it, and as the settings keep it.
    pub name: &'static str,
    /// As SearXNG calls the ways to ask it.
    pub keys: &'static [&'static str],
    /// It is asked every time and on from the start. The others are only for users who want them, and are asked when the first find little.
    pub is_first: bool,
}

/// Every search engine there is a choice of, those first that are asked first. Brave is none of them: since November 2026 it hides most addresses from programs.
pub const ENGINES: [Engine; 6] = [
    engine("Google", &["google cse"], true),
    engine("DuckDuckGo", &["duckduckgo web", "duckduckgo"], true),
    engine("Mojeek", &["mojeek"], false),
    engine("Startpage", &["startpage"], false),
    engine("Qwant", &["qwant"], false),
    engine("Yahoo", &["yahoo"], false),
];

/// The sources of a scientific search, which are all asked every time. Google Scholar blocks programs, Semantic Scholar's `robots.txt` keeps them out, and PubMed sorts by date instead of by what fits.
pub const SOURCES: [Engine; 4] = [
    engine("OpenAlex", &["openalex"], true),
    engine("Crossref", &["crossref"], true),
    engine("arXiv", &[ARXIV], true),
    engine("Open Library", &[OPEN_LIBRARY], true),
];

/// As SearXNG calls the two sources that need more care than the others.
pub const ARXIV: &str = "arxiv";
pub const OPEN_LIBRARY: &str = "openlibrary";

const fn engine(name: &'static str, keys: &'static [&'static str], is_first: bool) -> Engine {
    Engine {
        name,
        keys,
        is_first,
    }
}

/// The name people know for what SearXNG calls `key`.
pub fn known_name(key: &str) -> &str {
    let mut engines = ENGINES.iter().chain(&SOURCES);
    let engine = engines.find(|engine| engine.keys.contains(&key));
    engine.map_or(key, |engine| engine.name)
}

/// Which search engines get what agents search for.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SearchSettings {
    /// The names of those that get nothing.
    pub without: BTreeSet<String>,
    /// Riggy looks for a new version of the program behind it by itself.
    pub updates: bool,
    /// The user can search too, on SearXNG's own page in the browser.
    pub in_browser: bool,
    /// Where that page is on this computer.
    pub port: u16,
}

impl Default for SearchSettings {
    fn default() -> Self {
        Self {
            without: ENGINES
                .iter()
                .filter(|engine| !engine.is_first)
                .map(|engine| engine.name.into())
                .collect(),
            updates: false,
            in_browser: false,
            port: 8888,
        }
    }
}

impl SearchSettings {
    /// The port of the page for the user, if there is to be one.
    pub fn page(&self) -> Option<u16> {
        self.in_browser.then_some(self.port)
    }

    pub fn uses(&self, engine: &str) -> bool {
        !self.without.contains(engine)
    }

    pub fn set(&mut self, engine: &str, on: bool) {
        if on {
            self.without.remove(engine);
        } else {
            self.without.insert(engine.into());
        }
    }

    /// The keys of the sources for a scientific search.
    pub fn sources(&self) -> Vec<&'static str> {
        let used = SOURCES.iter().filter(|source| self.uses(source.name));
        used.flat_map(|source| source.keys).copied().collect()
    }

    /// The keys of the engines to ask first, and of those to ask when these find little.
    pub fn keys(&self) -> (Vec<&'static str>, Vec<&'static str>) {
        let used = ENGINES.iter().filter(|engine| self.uses(engine.name));
        let (first, others): (Vec<_>, Vec<_>) = used.partition(|engine| engine.is_first);
        let keys = |engines: Vec<&Engine>| {
            let keys = engines.iter().flat_map(|engine| engine.keys);
            keys.copied().collect::<Vec<_>>()
        };
        match (keys(first), keys(others)) {
            (first, others) if first.is_empty() => (others, Vec::new()),
            both => both,
        }
    }
}

/// Whether the page on which the user can search is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageState {
    #[default]
    Closed,
    Open,
    /// Its port cannot be had, and why.
    Blocked(String),
}

/// Why the search could not be sent.
#[derive(Debug, PartialEq, Eq)]
pub enum AskFailure {
    /// Other searches still need the old settings.
    Busy,
    Other(String),
}

impl From<String> for AskFailure {
    fn from(reason: String) -> Self {
        Self::Other(reason)
    }
}

impl From<&str> for AskFailure {
    fn from(reason: &str) -> Self {
        Self::Other(reason.into())
    }
}

impl std::fmt::Display for AskFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Busy => f.write_str("other searches still need the previous VPN settings"),
            Self::Other(reason) => f.write_str(reason),
        }
    }
}

/// What an agent or the user searches for.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub words: String,
    /// The code of a language, such as "de"; none for all.
    pub language: Option<String>,
    /// Only pages of this website.
    pub website: Option<String>,
    /// Only pages from this time until now.
    pub period: Option<Period>,
    /// Only papers and books, from sources of their own.
    #[serde(default)]
    pub scientific: bool,
    /// The user has agreed that engines which block this computer are asked through their VPNs.
    #[serde(default)]
    pub through_vpn: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Period {
    Day,
    Week,
    Month,
    Year,
}

impl Period {
    pub const ALL: [Self; 4] = [Self::Day, Self::Week, Self::Month, Self::Year];

    pub const fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
            Self::Year => "year",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|period| period.name() == name)
    }
}

/// A page that was found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hit {
    pub title: String,
    pub url: String,
    /// A piece of the page, as the search engine shows it.
    pub excerpt: String,
    /// The day it was published, if that is known.
    pub date: Option<String>,
    /// More about it if it is a paper or a book.
    pub work: Option<Work>,
}

/// What a scientific search knows about a paper or a book.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub authors: Vec<String>,
    pub journal: Option<String>,
    /// Without the address in front of it.
    pub doi: Option<String>,
    /// Such as "journal article" or "book".
    pub kind: Option<String>,
    /// Where its PDF file is, free to read.
    pub pdf: Option<String>,
}

/// What the search engines have answered together.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// The best first, each page once.
    pub hits: Vec<Hit>,
    pub silent: Vec<Silent>,
}

/// Why a search has brought nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Whoever has asked can do better, or the user wants it so.
    Asked(String),
    /// The search engines do not answer, or the program that asks them does not run.
    Unanswered(String),
    /// The search engines do not answer. The user has VPNs for this, but wants to be asked before they are used.
    NeedsVpn(String),
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::Asked(reason) | Self::Unanswered(reason) | Self::NeedsVpn(reason)) = self;
        f.write_str(reason)
    }
}

impl From<String> for Fault {
    fn from(reason: String) -> Self {
        Self::Asked(reason)
    }
}

/// A search engine that has not answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Silent {
    pub engine: String,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_engine_that_is_switched_off_gets_nothing() {
        let mut settings = SearchSettings::default();
        let usual = ["google cse", "duckduckgo web", "duckduckgo"];
        assert_eq!(settings.keys(), (usual.into(), Vec::new()));
        settings.set("Mojeek", true);
        let (_, others) = settings.keys();
        assert_eq!(others, ["mojeek"]);
        settings.set("Google", false);
        assert!(!settings.uses("Google"));
        assert!(!settings.keys().0.contains(&"google cse"));
        for engine in ENGINES.iter().filter(|engine| engine.is_first) {
            settings.set(engine.name, false);
        }
        // The others take their place.
        assert_eq!(settings.keys(), (others, Vec::new()));
        settings.set("Google", true);
        assert_eq!(settings.keys().0, ["google cse"]);
    }
}
