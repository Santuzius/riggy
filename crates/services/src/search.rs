//! Searching the web with several search engines at once.

use std::collections::HashSet;

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{Found, Hit, Query, SearchSettings, Silent};

/// With fewer results the other engines are asked too.
const FEW: usize = 5;
/// As many results as an answer has at most.
const MOST: usize = 20;
/// How long engines stay blocked, in minutes, by words in their reason. SearXNG asks them again after that.
const BLOCKED: [(&str, u32); 4] = [
    ("captcha", 10),
    ("too many requests", 3),
    ("access denied", 3),
    ("suspended", 3),
];

/// Asks the engines that these settings allow. An error is a sentence for whoever has asked.
pub fn search(
    engines: &dyn SearchEngines,
    settings: &SearchSettings,
    query: &Query,
) -> Result<Found, String> {
    let (words, website) = without_operator(query);
    if words.is_empty() {
        return Err("There is nothing to search for: `words` is empty.".into());
    }
    let (first, others) = settings.keys();
    if first.is_empty() {
        return Err("All search engines are switched off in Riggy's settings.".into());
    }
    let asked = Query {
        words: match &website {
            Some(website) => format!("{words} site:{website}"),
            None => words,
        },
        website: None,
        ..query.clone()
    };
    let host = website.as_deref().map(host);
    let mut found = Found::default();
    for keys in [first, others] {
        if keys.is_empty() || found.hits.len() >= FEW {
            continue;
        }
        match engines.ask(&asked, &keys) {
            Ok(more) => add(&mut found, more, host.as_deref()),
            // The second try must not cost the results of the first one.
            Err(_) if !found.hits.is_empty() => {}
            Err(reason) => return Err(format!("The search does not work: {reason}.")),
        }
    }
    found.hits.truncate(MOST);
    match (found.hits.is_empty(), wait(&found.silent)) {
        (true, Some((names, minutes))) => Err(format!(
            "No results, and some search engines are blocked for now ({names}). Wait about {minutes} minutes and search for the same again, before you try other words."
        )),
        _ => Ok(found),
    }
}

/// The words without a website that is written among them, and the website.
fn without_operator(query: &Query) -> (String, Option<String>) {
    let (sites, words): (Vec<_>, Vec<_>) = query
        .words
        .split_whitespace()
        .partition(|word| word.starts_with("site:") && word.len() > "site:".len());
    let written = sites.first().map(|site| site["site:".len()..].to_owned());
    let website = query.website.clone().or(written);
    let website = website.map(|website| {
        let bare = website.trim().trim_end_matches('/');
        let bare = bare.split_once("://").map_or(bare, |(_, rest)| rest);
        bare.strip_prefix("www.").unwrap_or(bare).to_owned()
    });
    (
        words.join(" "),
        website.filter(|website| !website.is_empty()),
    )
}

/// The name of the computer in an address, with or without `https://`.
fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    host.to_ascii_lowercase()
}

/// Adds what is new, and only from this website if there is one: not every engine keeps to it.
fn add(found: &mut Found, more: Found, website: Option<&str>) {
    let is_right = |hit: &Hit| {
        website.is_none_or(|website| {
            let host = host(&hit.url);
            host.strip_suffix(website)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    };
    let mut known: HashSet<String> = found.hits.iter().map(|hit| hit.url.clone()).collect();
    let hits = more.hits.into_iter().filter(is_right);
    let new = hits.filter(|hit| known.insert(hit.url.clone()));
    found.hits.extend(new);
    found.silent.extend(more.silent);
}

/// The engines that are blocked, with their reasons, and when to ask the first of them again.
fn wait(silent: &[Silent]) -> Option<(String, u32)> {
    let blocked = silent.iter().filter_map(|engine| {
        let reason = engine.reason.to_lowercase();
        let (_, minutes) = BLOCKED.iter().find(|(word, _)| reason.contains(word))?;
        Some((format!("{}: {}", engine.engine, engine.reason), *minutes))
    });
    let (names, minutes): (Vec<_>, Vec<_>) = blocked.unzip();
    Some((names.join(", "), minutes.into_iter().min()?))
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    /// Answers with what is prepared, and keeps what it was asked.
    #[derive(Default)]
    struct Fake {
        answers: Mutex<Vec<Result<Found, String>>>,
        asked: Mutex<Vec<(Query, Vec<String>)>>,
    }

    impl Fake {
        fn with(answers: impl IntoIterator<Item = Result<Found, String>>) -> Self {
            let mut answers: Vec<_> = answers.into_iter().collect();
            answers.reverse();
            Self {
                answers: answers.into(),
                asked: Mutex::default(),
            }
        }

        fn searched(&self, query: Query) -> Result<Found, String> {
            search(self, &SearchSettings::default(), &query)
        }

        fn times(&self) -> usize {
            self.asked.lock().unwrap().len()
        }
    }

    impl SearchEngines for Fake {
        fn ask(&self, query: &Query, engines: &[&str]) -> Result<Found, String> {
            let engines = engines.iter().map(|&engine| engine.into()).collect();
            self.asked.lock().unwrap().push((query.clone(), engines));
            self.answers.lock().unwrap().pop().unwrap()
        }
    }

    fn pages(urls: &[&str]) -> Found {
        let hits = urls.iter().map(|&url| Hit {
            url: url.into(),
            ..Hit::default()
        });
        Found {
            hits: hits.collect(),
            silent: Vec::new(),
        }
    }

    fn blocked(reason: &str) -> Found {
        Found {
            silent: vec![Silent {
                engine: "brave".into(),
                reason: reason.into(),
            }],
            ..Found::default()
        }
    }

    fn words(words: &str) -> Query {
        Query {
            words: words.into(),
            ..Query::default()
        }
    }

    const FIVE: [&str; 5] = [
        "https://a",
        "https://b",
        "https://c",
        "https://d",
        "https://e",
    ];

    #[test]
    fn the_other_engines_are_asked_only_when_the_first_find_little() {
        let enough = Fake::with([Ok(pages(&FIVE))]);
        assert_eq!(enough.searched(words("riggy")).unwrap().hits.len(), 5);
        assert_eq!(enough.times(), 1);

        let little = Fake::with([
            Ok(pages(&["https://a"])),
            Ok(pages(&["https://a", "https://b"])),
        ]);
        let found = little.searched(words("riggy")).unwrap();
        assert_eq!(found, pages(&["https://a", "https://b"]));
        assert!(little.asked.lock().unwrap()[1].1.contains(&"mojeek".into()));

        let half = Fake::with([Ok(pages(&["https://a"])), Err("gone".into())]);
        assert_eq!(
            half.searched(words("riggy")).unwrap(),
            pages(&["https://a"])
        );
    }

    #[test]
    fn a_website_keeps_other_pages_out() {
        let urls = [
            "https://github.com/a",
            "https://docs.github.com/b",
            "https://notgithub.com/c",
            "https://example.org/github.com",
        ];
        let wanted = pages(&urls[..2]);
        let given = Query {
            website: Some("https://www.github.com/".into()),
            ..words("riggy")
        };
        for query in [given, words("site:github.com riggy")] {
            let fake = Fake::with([Ok(pages(&urls)), Ok(Found::default())]);
            assert_eq!(fake.searched(query).unwrap(), wanted);
            let asked = fake.asked.lock().unwrap();
            assert_eq!(asked[0].0, words("riggy site:github.com"));
        }
        let folder = Query {
            website: Some("github.com/Santuzius".into()),
            ..words("riggy")
        };
        let fake = Fake::with([Ok(pages(&urls)), Ok(Found::default())]);
        assert_eq!(fake.searched(folder).unwrap(), wanted);
        assert_eq!(
            fake.asked.lock().unwrap()[0].0.words,
            "riggy site:github.com/Santuzius"
        );
    }

    #[test]
    fn blocked_engines_are_a_reason_to_wait() {
        let fake = Fake::with([
            Ok(blocked("CAPTCHA")),
            Ok(blocked("Suspended: too many requests")),
        ]);
        let reason = fake.searched(words("riggy")).unwrap_err();
        assert!(reason.contains("about 3 minutes"));
        assert!(reason.contains("brave: CAPTCHA"));
        // Nothing found is an answer too.
        let fake = Fake::with([Ok(blocked("parsing error")), Ok(Found::default())]);
        assert_eq!(fake.searched(words("riggy")).unwrap().hits, []);
    }

    #[test]
    fn a_search_that_cannot_work_says_why() {
        let fake = Fake::with([Err("SearXNG is not installed".into())]);
        let reason = fake.searched(words("riggy")).unwrap_err();
        assert!(reason.contains("SearXNG is not installed."));
        assert!(fake.searched(words(" ")).unwrap_err().contains("empty"));
        let mut settings = SearchSettings::default();
        for engine in riggy_domain::search::ENGINES {
            settings.set(engine.name, false);
        }
        let reason = search(&fake, &settings, &words("riggy")).unwrap_err();
        assert!(reason.contains("switched off"));
        assert_eq!(fake.times(), 1);
    }
}
