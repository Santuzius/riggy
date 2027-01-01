//! Searching the web with several search engines at once.

use std::collections::HashSet;

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{Fault, Found, Hit, Query, SearchSettings, Silent, Way, known_name};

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

/// Asks the engines that these settings allow. An error is made of sentences for whoever has asked.
pub fn search(
    engines: &dyn SearchEngines,
    settings: &SearchSettings,
    query: &Query,
) -> Result<Found, Fault> {
    let (words, website) = without_operator(query);
    if words.is_empty() {
        return Err(Fault::Asked(
            "There is nothing to search for: `words` is empty.".into(),
        ));
    }
    let (first, others) = settings.keys();
    if first.is_empty() {
        return Err(Fault::Asked(
            "All search engines are switched off in Riggy's settings.".into(),
        ));
    }
    let vpn = settings.vpn.file.trim();
    if query.through_vpn && vpn.is_empty() {
        return Err(Fault::Asked(
            "The user has chosen no VPN for the search in Riggy's settings.".into(),
        ));
    }
    let may_use_vpn = !vpn.is_empty() && (settings.vpn.by_itself || query.through_vpn);
    let asked = Query {
        language: query.language.as_deref().map(language).transpose()?,
        words: match &website {
            Some(website) => format!("{words} site:{website}"),
            None => words,
        },
        website: None,
        ..query.clone()
    };
    let host = website.as_deref().map(host);
    let mut found = Found::default();
    // Why the VPN has not helped, if it was used.
    let mut vpn_fault = None;
    for keys in [first, others] {
        if keys.is_empty() || found.hits.len() >= FEW {
            continue;
        }
        match engines.ask(&asked, &keys, Way::Direct) {
            Ok(more) => add(&mut found, more, host.as_deref()),
            // The second try must not cost the results of the first one.
            Err(_) if !found.hits.is_empty() => {}
            Err(reason) => {
                return Err(Fault::Unanswered(format!(
                    "The search does not work: {reason}."
                )));
            }
        }
        let is_blocked = |key: &&&str| {
            let mut silent = found.silent.iter();
            silent.any(|engine| engine.engine == ***key && blocked_for(engine).is_some())
        };
        let blocked: Vec<_> = keys.iter().filter(is_blocked).copied().collect();
        // A VPN that does not work is not tried a second time.
        let is_broken = matches!(vpn_fault, Some(Some(_)));
        if !may_use_vpn || is_broken || blocked.is_empty() || found.hits.len() >= FEW {
            continue;
        }
        match engines.ask(&asked, &blocked, Way::Vpn(vpn)) {
            Ok(more) => {
                let is_silent = |key: &str| more.silent.iter().any(|engine| engine.engine == key);
                // The reasons that the others gave at first still hold.
                let answered = |key: &str| blocked.contains(&key) && !is_silent(key);
                found.silent.retain(|engine| !answered(&engine.engine));
                vpn_fault = Some(None);
                let hits = more.hits;
                let silent = Vec::new();
                add(&mut found, Found { hits, silent }, host.as_deref());
            }
            Err(reason) => vpn_fault = Some(Some(reason)),
        }
    }
    found.hits.truncate(MOST);
    let Some((names, minutes)) = wait(&found.silent).filter(|_| found.hits.is_empty()) else {
        return Ok(found);
    };
    let vpn_result = match vpn_fault {
        Some(Some(reason)) => format!(" The user's VPN does not work: {reason}."),
        Some(None) => " They do not answer through the user's VPN either.".into(),
        None => String::new(),
    };
    let reason = format!(
        "No results, and these search engines do not answer at the moment: {names}.{vpn_result} The same search may work again in about {minutes} minutes."
    );
    Err(if vpn.is_empty() || may_use_vpn {
        Fault::Unanswered(reason)
    } else {
        Fault::NeedsVpn(reason)
    })
}

/// The words without a website that is written among them, and the website.
fn without_operator(query: &Query) -> (String, Option<String>) {
    let (sites, words): (Vec<_>, Vec<_>) = query
        .words
        .split_whitespace()
        .partition(|word| without_start(word, "site:").is_some_and(|site| !site.is_empty()));
    let written = sites.first().and_then(|site| without_start(site, "site:"));
    let written = written.map(Into::into);
    let website = query.website.clone().or(written);
    let website = website.map(|website| {
        let bare = website.trim().trim_end_matches('/');
        let bare = bare.split_once("://").map_or(bare, |(_, rest)| rest);
        // Also "*.github.com" and ".de".
        let bare = bare.trim_start_matches(['*', '.']);
        without_start(bare, "www.").unwrap_or(bare).to_owned()
    });
    (
        words.join(" "),
        website.filter(|website| !website.is_empty()),
    )
}

/// `text` without `start`, which may be written in capitals.
fn without_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (begin, rest) = text.split_at_checked(start.len())?;
    begin.eq_ignore_ascii_case(start).then_some(rest)
}

/// The code of a language as SearXNG takes it: "de" or "de-AT".
fn language(code: &str) -> Result<String, String> {
    let (language, country) = match code.split_once(['-', '_']) {
        Some((language, country)) => (language, Some(country)),
        None => (code, None),
    };
    let is_code = |part: &str, lengths: &[usize]| {
        lengths.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
    };
    if !is_code(language, &[2, 3]) || !country.is_none_or(|country| is_code(country, &[2])) {
        return Err(format!(
            "{code:?} is no code of a language. Write it like `de` or `de-AT`."
        ));
    }
    let language = language.to_ascii_lowercase();
    Ok(match country {
        Some(country) => format!("{language}-{}", country.to_ascii_uppercase()),
        None => language,
    })
}

/// The name of the computer in an address, with or without `https://`, as computers write it: "xn--mller-kva.de" for "Müller.de".
fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_ascii_lowercase())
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

/// How many minutes this engine stays blocked, if it is that.
fn blocked_for(engine: &Silent) -> Option<u32> {
    let reason = engine.reason.to_lowercase();
    let known = BLOCKED.iter().find(|(word, _)| reason.contains(word));
    known.map(|(_, minutes)| *minutes)
}

/// The engines that are blocked, with their reasons, and when to ask the first of them again.
fn wait(silent: &[Silent]) -> Option<(String, u32)> {
    let blocked = silent.iter().filter_map(|engine| {
        let minutes = blocked_for(engine)?;
        Some((known_name(&engine.engine), &engine.reason, minutes))
    });
    let blocked: Vec<_> = blocked.collect();
    let minutes = blocked.iter().map(|(_, _, minutes)| *minutes).min()?;
    // Some are asked in two ways.
    let mut known = HashSet::new();
    let names = blocked.iter().filter(|(name, ..)| known.insert(*name));
    let names: Vec<_> = names
        .map(|(name, reason, _)| format!("{name} ({reason})"))
        .collect();
    Some((names.join(", "), minutes))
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
        /// The files of the VPN that was used.
        vpns: Mutex<Vec<String>>,
    }

    impl Fake {
        fn with(answers: impl IntoIterator<Item = Result<Found, String>>) -> Self {
            let mut answers: Vec<_> = answers.into_iter().collect();
            answers.reverse();
            Self {
                answers: answers.into(),
                ..Self::default()
            }
        }

        fn searched(&self, query: Query) -> Result<Found, Fault> {
            let mut settings = SearchSettings::default();
            settings.set("Mojeek", true);
            search(self, &settings, &query)
        }

        fn times(&self) -> usize {
            self.asked.lock().unwrap().len()
        }
    }

    impl SearchEngines for Fake {
        fn ask(&self, query: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, String> {
            if let Way::Vpn(file) = way {
                self.vpns.lock().unwrap().push(file.into());
            }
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
                engine: "duckduckgo".into(),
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
    fn a_website_may_be_written_in_many_ways() {
        let urls = ["https://www.xn--mller-kva.de/a", "https://example.org"];
        for website in ["müller.de", "https://WWW.Müller.de/", "*.MÜLLER.de", ".de"] {
            let given = Query {
                website: Some(website.into()),
                ..words("riggy")
            };
            for query in [given, words(&format!("riggy Site:{website}"))] {
                let fake = Fake::with([Ok(pages(&urls)), Ok(Found::default())]);
                let found = fake.searched(query).unwrap();
                assert_eq!(found, pages(&urls[..1]), "{website}");
            }
        }
    }

    #[test]
    fn a_language_is_a_code() {
        assert_eq!(language("DE").unwrap(), "de");
        assert_eq!(language("de_at").unwrap(), "de-AT");
        for wrong in ["German", "d", "de-", "zh-Hans"] {
            assert!(language(wrong).unwrap_err().contains("no code"));
        }
    }

    #[test]
    fn blocked_engines_are_a_reason_to_wait() {
        let fake = Fake::with([
            Ok(blocked("CAPTCHA")),
            Ok(blocked("Suspended: too many requests")),
        ]);
        let Err(Fault::Unanswered(reason)) = fake.searched(words("riggy")) else {
            panic!("it is the fault of the engines");
        };
        assert!(reason.contains("about 3 minutes"));
        assert!(
            reason.contains("moment: DuckDuckGo (CAPTCHA). "),
            "{reason}"
        );
        // Nothing found is an answer too.
        let fake = Fake::with([Ok(blocked("parsing error")), Ok(Found::default())]);
        assert_eq!(fake.searched(words("riggy")).unwrap().hits, []);
    }

    #[test]
    fn a_vpn_reaches_engines_that_block() {
        let vpn = |by_itself| {
            let mut settings = SearchSettings::default();
            settings.vpn.file = "proton.conf".into();
            settings.vpn.by_itself = by_itself;
            settings
        };
        let agreed = Query {
            through_vpn: true,
            ..words("riggy")
        };
        for (settings, query) in [(vpn(true), words("riggy")), (vpn(false), agreed.clone())] {
            let fake = Fake::with([Ok(blocked("CAPTCHA")), Ok(pages(&FIVE))]);
            let found = search(&fake, &settings, &query).unwrap();
            assert_eq!(found, pages(&FIVE));
            // Only the one that blocks is asked again, and the others are not needed.
            assert_eq!(fake.asked.lock().unwrap()[1].1, ["duckduckgo"]);
            assert_eq!(*fake.vpns.lock().unwrap(), ["proton.conf"]);
        }
        // Enough has been found without it.
        let enough = Found {
            silent: blocked("CAPTCHA").silent,
            ..pages(&FIVE)
        };
        let fake = Fake::with([Ok(enough)]);
        search(&fake, &vpn(true), &words("riggy")).unwrap();
        assert_eq!(fake.times(), 1);
        // The user has not chosen any.
        let reason = Fake::default().searched(agreed).unwrap_err();
        assert!(matches!(reason, Fault::Asked(_)));
    }

    #[test]
    fn the_user_is_asked_before_the_vpn_is_used() {
        let mut settings = SearchSettings::default();
        settings.vpn.file = "proton.conf".into();
        let fake = Fake::with([Ok(blocked("CAPTCHA")), Ok(Found::default())]);
        let reason = search(&fake, &settings, &words("riggy")).unwrap_err();
        assert!(matches!(reason, Fault::NeedsVpn(why) if why.contains("DuckDuckGo (CAPTCHA)")));
        assert!(fake.vpns.lock().unwrap().is_empty());
    }

    #[test]
    fn a_vpn_that_does_not_help_is_named() {
        let mut settings = SearchSettings::default();
        settings.vpn.file = "proton.conf".into();
        settings.vpn.by_itself = true;
        for (answer, told) in [
            (Ok(blocked("timeout")), "through the user's VPN either."),
            (Err("no file".into()), "VPN does not work: no file."),
        ] {
            let fake = Fake::with([Ok(blocked("CAPTCHA")), answer]);
            let Err(Fault::Unanswered(reason)) = search(&fake, &settings, &words("riggy")) else {
                panic!("it is the fault of the engines");
            };
            assert!(reason.contains("DuckDuckGo (CAPTCHA)"), "{reason}");
            assert!(reason.contains(told), "{reason}");
        }
    }

    #[test]
    fn a_search_that_cannot_work_says_why() {
        let fake = Fake::with([Err("SearXNG is not installed".into())]);
        let reason = "The search does not work: SearXNG is not installed.";
        assert_eq!(
            fake.searched(words("riggy")),
            Err(Fault::Unanswered(reason.into()))
        );
        let reason = fake.searched(words(" ")).unwrap_err();
        assert!(reason.to_string().contains("empty"));
        let mut settings = SearchSettings::default();
        for engine in riggy_domain::search::ENGINES {
            settings.set(engine.name, false);
        }
        let reason = search(&fake, &settings, &words("riggy")).unwrap_err();
        assert!(matches!(reason, Fault::Asked(why) if why.contains("switched off")));
        assert_eq!(fake.times(), 1);
    }
}
