//! Searching for papers and books: every source is asked on its own, and what they know about the same work is put together.

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{
    ARXIV, Engine, Fault, Found, Hit, OPEN_LIBRARY, Query, SearchSettings, Silent, is_warned,
};
use riggy_domain::vpn::{VpnSettings, VpnUse, Way};

use super::chosen::{self, Answer};
use super::{MOST, blocked_for, trouble, wait};

/// Words that arXiv does not count, so that nothing contains them.
const SMALL_WORDS: [&str; 24] = [
    "a", "all", "an", "and", "are", "as", "at", "by", "do", "for", "from", "how", "in", "is", "it",
    "not", "of", "on", "or", "the", "to", "what", "with", "you",
];

/// Asks these sources at the same time, each in the ways that the user allows until it answers, and those with a warning in the one way chosen for them.
pub(super) fn search(
    engines: &dyn SearchEngines,
    settings: &SearchSettings,
    vpn: &VpnSettings,
    ways: &[Way<'_>],
    query: &Query,
) -> Result<Found, Fault> {
    let sources = settings.sources();
    let answers: Vec<_> = std::thread::scope(|scope| {
        let ask = |source: &Engine| {
            let key = source.keys[0];
            let query = words_for(key, query);
            let mut answer = match source.warning {
                Some(_) => chosen::ask(engines, source, settings, vpn, &query),
                None => answer(engines, key, ways, &query),
            };
            answer.hits.retain(|hit| is_right(key, hit, &query));
            answer
        };
        let asked = sources
            .iter()
            .map(|source| scope.spawn(move || ask(source)));
        // All are started before the first is waited for.
        let asked: Vec<_> = asked.collect();
        asked
            .into_iter()
            .map(|answer| answer.join().unwrap_or_default())
            .collect()
    });
    let silent: Vec<_> = answers
        .iter()
        .filter_map(|answer| answer.silent.clone())
        .collect();
    let hits = together(answers.into_iter().map(|answer| answer.hits).collect());
    if !hits.is_empty() || silent.len() < sources.len() {
        return Ok(Found { hits, silent });
    }
    let mut reason = trouble(&silent, true, false).unwrap_or_default();
    if let Some(minutes) = wait(&silent) {
        reason += &format!(" The same search may work again in about {minutes} minutes.");
    }
    let can_ask = vpn.usage == VpnUse::Ask && !query.through_vpn && !vpn.files().is_empty();
    Err(match can_ask && silent.iter().any(may_go_elsewhere) {
        true => Fault::NeedsVpn(reason),
        false => Fault::Unanswered(reason),
    })
}

fn answer(engines: &dyn SearchEngines, source: &str, ways: &[Way<'_>], query: &Query) -> Answer {
    let mut answer = Answer::default();
    for &way in ways {
        match engines.ask(query, &[source], way) {
            Ok(mut found) => {
                answer.silent = found.silent.pop();
                answer.hits = found.hits;
            }
            Err(failure) => {
                answer = Answer::silent(source, chosen::told(failure, way));
                if matches!(way, Way::Vpn(_)) {
                    continue;
                }
            }
        }
        if !answer.silent.as_ref().is_some_and(may_go_elsewhere) {
            break;
        }
    }
    answer
}

/// Whether the source may be asked through another VPN. Those without a warning are free interfaces with a limit for everyone, and a VPN is no way around that.
fn may_go_elsewhere(silent: &Silent) -> bool {
    let reason = silent.reason.to_lowercase();
    !is_warned(&silent.engine)
        && blocked_for(silent).is_some()
        && !reason.contains("too many requests")
}

/// The search as this source understands it best.
fn words_for(source: &str, query: &Query) -> Query {
    let words = match source {
        ARXIV => for_arxiv(&query.words),
        _ => query.words.clone(),
    };
    Query {
        words,
        ..query.clone()
    }
}

/// Lets arXiv look for all words; otherwise one of them is enough for it, and most of what it finds has nothing to do with the rest. What stands in quotation marks stays together.
fn for_arxiv(words: &str) -> String {
    let parts = words.split('"').enumerate().flat_map(|(number, part)| {
        let is_quoted = number % 2 == 1;
        if is_quoted {
            let part = part.trim();
            return Vec::from_iter((!part.is_empty()).then(|| format!("\"{part}\"")));
        }
        let words = part.split_whitespace();
        let words = words.map(|word| word.trim_matches(|sign: char| !sign.is_alphanumeric()));
        let counts =
            |word: &&str| !word.is_empty() && !SMALL_WORDS.contains(&word.to_lowercase().as_str());
        words.filter(counts).map(Into::into).collect()
    });
    let parts: Vec<String> = parts.collect();
    match parts.is_empty() {
        true => words.into(),
        false => parts.join(" AND "),
    }
}

/// Leaves out data sets, and books in which hardly any of the words stand: Open Library also finds those whose text has them somewhere.
fn is_right(source: &str, hit: &Hit, query: &Query) -> bool {
    let work = hit.work.as_ref();
    if work.is_some_and(|work| work.kind.as_deref() == Some("dataset")) {
        return false;
    }
    if source != OPEN_LIBRARY {
        return true;
    }
    let authors = work.map(|work| work.authors.join(" ")).unwrap_or_default();
    let known = format!("{} {authors}", hit.title).to_lowercase();
    let words = query.words.to_lowercase();
    let words = words.split(|sign: char| !sign.is_alphanumeric());
    let words: Vec<_> = words
        .filter(|word| !word.is_empty() && !SMALL_WORDS.contains(word))
        .collect();
    let there = words.iter().filter(|word| known.contains(**word)).count();
    there * 2 >= words.len()
}

/// The best of each source first, then the second of each, and so on. Every work is there once, with what any of the sources knows about it.
pub(super) fn together(sources: Vec<Vec<Hit>>) -> Vec<Hit> {
    let most = sources.iter().map(Vec::len).max().unwrap_or_default();
    let mut sources: Vec<_> = sources.into_iter().map(Vec::into_iter).collect();
    let mut all: Vec<(String, Hit)> = Vec::new();
    for _ in 0..most {
        for hit in sources.iter_mut().filter_map(Iterator::next) {
            let key = key(&hit);
            match all.iter_mut().find(|(known, _)| *known == key) {
                Some((_, known)) => complete(known, hit),
                None => all.push((key, hit)),
            }
        }
    }
    all.into_iter().map(|(_, hit)| hit).take(MOST).collect()
}

/// What is the same for the same work in all sources: its DOI, which arXiv gives to each of its papers too.
fn key(hit: &Hit) -> String {
    let doi = hit.work.as_ref().and_then(|work| work.doi.as_ref());
    if let Some(doi) = doi {
        return doi.to_lowercase();
    }
    let Some((_, number)) = hit.url.split_once("arxiv.org/abs/") else {
        return hit.url.clone();
    };
    // Without the version, as in "2307.16895v1".
    let number = match number.rsplit_once('v') {
        Some((number, version)) if version.bytes().all(|byte| byte.is_ascii_digit()) => number,
        _ => number,
    };
    format!("10.48550/arxiv.{}", number.to_lowercase())
}

/// Adds to `known` what only the other source knows about this work.
fn complete(known: &mut Hit, other: Hit) {
    if known.excerpt.is_empty() {
        known.excerpt = other.excerpt;
    }
    known.date = known.date.take().or(other.date);
    let (Some(work), Some(more)) = (&mut known.work, other.work) else {
        return;
    };
    if work.authors.is_empty() {
        work.authors = more.authors;
    }
    work.journal = work.journal.take().or(more.journal);
    work.kind = work.kind.take().or(more.kind);
    work.pdf = work.pdf.take().or(more.pdf);
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use riggy_domain::search::{AskFailure, Work};

    use super::*;

    fn paper(title: &str, url: &str, doi: Option<&str>) -> Hit {
        Hit {
            title: title.into(),
            url: url.into(),
            work: Some(Work {
                doi: doi.map(Into::into),
                ..Work::default()
            }),
            ..Hit::default()
        }
    }

    /// Answers for each source as the test wants it, and keeps who was asked in which way.
    struct Fake<F>(F, Mutex<Vec<String>>);

    impl<F: Fn(&str) -> Result<Found, AskFailure> + Send + Sync> SearchEngines for Fake<F> {
        fn ask(&self, _: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, AskFailure> {
            let way = match way {
                Way::Direct => "direct",
                Way::Vpn(file) => file,
            };
            let asked = format!("{} {way}", engines[0]);
            self.1.lock().unwrap().push(asked);
            self.0(engines[0])
        }
    }

    fn searched<F: Fn(&str) -> Result<Found, AskFailure> + Send + Sync>(
        fake: &Fake<F>,
        query: Query,
    ) -> Result<Found, Fault> {
        searched_with(fake, &SearchSettings::default(), query)
    }

    fn searched_with<F: Fn(&str) -> Result<Found, AskFailure> + Send + Sync>(
        fake: &Fake<F>,
        settings: &SearchSettings,
        query: Query,
    ) -> Result<Found, Fault> {
        let vpn = VpnSettings {
            files: vec!["vpn".into(), "other".into()],
            usage: VpnUse::WhenBlocked,
            ..VpnSettings::default()
        };
        let query = Query {
            scientific: true,
            ..query
        };
        super::super::search(fake, settings, &vpn, &query)
    }

    fn words(words: &str) -> Query {
        Query {
            words: words.into(),
            ..Query::default()
        }
    }

    fn silence(source: &str, reason: &str) -> Found {
        Found {
            silent: vec![Silent {
                engine: source.into(),
                reason: reason.into(),
            }],
            ..Found::default()
        }
    }

    #[test]
    fn a_work_that_several_sources_know_is_there_once() {
        let fake = Fake(
            |source: &str| {
                let mut hit = match source {
                    "openalex" => {
                        paper("Conformal", "https://a", Some("10.48550/arXiv.2010.09107"))
                    }
                    ARXIV => paper("Conformal", "https://arxiv.org/abs/2010.09107v15", None),
                    OPEN_LIBRARY => paper("The Conspirators", "https://b", None),
                    _ => paper("Conformal in R", "https://c", Some("10.1/r")),
                };
                if source == ARXIV {
                    hit.excerpt = "We develop".into();
                }
                Ok(Found {
                    hits: vec![hit],
                    silent: Vec::new(),
                })
            },
            Mutex::default(),
        );
        let hits = searched(&fake, words("conformal prediction")).unwrap().hits;
        let titles: Vec<_> = hits.iter().map(|hit| hit.title.as_str()).collect();
        assert_eq!(titles, ["Conformal", "Conformal in R"]);
        assert_eq!(hits[0].excerpt, "We develop");
    }

    #[test]
    fn a_vpn_is_no_way_around_a_limit() {
        let fake = Fake(
            |source: &str| {
                let reason = if source == "crossref" {
                    "access denied"
                } else {
                    "too many requests"
                };
                Ok(silence(source, reason))
            },
            Mutex::default(),
        );
        let fault = searched(&fake, words("load")).unwrap_err();
        assert!(
            matches!(&fault, Fault::Unanswered(reason) if reason.contains("OpenAlex (too many requests)"))
        );
        let mut asked = fake.1.into_inner().unwrap();
        asked.sort();
        let all = [
            "arxiv direct",
            "crossref direct",
            "crossref other",
            "crossref vpn",
            "openalex direct",
            "openlibrary direct",
        ];
        assert_eq!(asked, all);
    }

    #[test]
    fn a_source_with_a_warning_has_only_its_own_way() {
        let mut settings = SearchSettings::default();
        for source in riggy_domain::search::SOURCES {
            settings.set(source.name, source.warning.is_some());
        }
        settings
            .ways
            .insert("Semantic Scholar".into(), "other".into());
        settings.ways.insert("PubMed".into(), "gone".into());
        let fake = Fake(
            |source: &str| Ok(silence(source, "access denied")),
            Mutex::default(),
        );
        let fault = searched_with(&fake, &settings, words("load")).unwrap_err();
        assert!(
            matches!(&fault, Fault::Unanswered(reason) if reason.contains("PubMed (the VPN chosen")),
            "{fault}"
        );
        let mut asked = fake.1.into_inner().unwrap();
        asked.sort();
        assert_eq!(asked, ["google scholar direct", "semantic scholar other"]);
    }

    #[test]
    fn one_silent_source_does_not_matter() {
        let fake = Fake(
            |source: &str| match source {
                "crossref" => Ok(Found::default()),
                _ => Err(AskFailure::Other("it does not start".into())),
            },
            Mutex::default(),
        );
        assert!(searched(&fake, words("load")).unwrap().hits.is_empty());
    }

    #[test]
    fn neither_a_website_nor_a_period_goes_with_it() {
        let fake = Fake(|_: &str| Ok(Found::default()), Mutex::default());
        let fault = searched(&fake, words("load site:arxiv.org")).unwrap_err();
        assert!(matches!(fault, Fault::Asked(_)));
        assert!(fake.1.into_inner().unwrap().is_empty());
    }

    #[test]
    fn arxiv_looks_for_all_words() {
        let all = for_arxiv("The stability of \"power systems\", (Kundur)");
        assert_eq!(all, "stability AND \"power systems\" AND Kundur");
        assert_eq!(for_arxiv("to be"), "be");
        assert_eq!(for_arxiv("how to"), "how to");
    }
}
