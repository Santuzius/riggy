use std::sync::Mutex;

use riggy_domain::search::AskFailure;
use riggy_domain::vpn::Way;

use super::*;

/// Answers with what is prepared, and keeps what it was asked.
#[derive(Default)]
struct Fake {
    answers: Mutex<Vec<Result<Found, AskFailure>>>,
    /// The same for the engines with a warning, which are asked at the same time.
    warned: Mutex<Vec<Result<Found, AskFailure>>>,
    asked: Mutex<Vec<(Query, Vec<String>)>>,
    /// The files of the VPN that was used.
    vpns: Mutex<Vec<String>>,
}

impl Fake {
    fn with(answers: impl IntoIterator<Item = Result<Found, AskFailure>>) -> Self {
        let mut answers: Vec<_> = answers.into_iter().collect();
        answers.reverse();
        Self {
            answers: answers.into(),
            ..Self::default()
        }
    }

    /// What the engine with a warning answers.
    fn and(self, warned: Result<Found, AskFailure>) -> Self {
        self.warned.lock().unwrap().push(warned);
        self
    }

    /// With an engine that has a warning.
    fn searched(&self, query: Query) -> Result<Found, Fault> {
        let mut settings = SearchSettings::default();
        settings.set("Mojeek", true);
        search(self, &settings, &VpnSettings::default(), &query)
    }

    fn times(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

impl SearchEngines for Fake {
    fn ask(&self, query: &Query, engines: &[&str], way: Way<'_>) -> Result<Found, AskFailure> {
        if let Way::Vpn(file) = way {
            self.vpns.lock().unwrap().push(file.into());
        }
        let answers = match engines == ["mojeek"] {
            true => &self.warned,
            false => &self.answers,
        };
        let engines = engines.iter().map(|&engine| engine.into()).collect();
        self.asked.lock().unwrap().push((query.clone(), engines));
        answers.lock().unwrap().pop().unwrap()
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
fn always_without_files_sends_no_search() {
    let fake = Fake::default();
    let vpn = VpnSettings {
        usage: VpnUse::Always,
        files: vec![" ".into()],
        ..VpnSettings::default()
    };
    assert_eq!(
        search(&fake, &SearchSettings::default(), &vpn, &words("riggy")),
        Err(Fault::Asked(NO_FILES_IN_ALWAYS.into()))
    );
    assert_eq!(fake.times(), 0);
}

#[test]
fn another_route_can_answer_while_the_search_program_waits_for_settings() {
    let fake = Fake::with([
        Ok(blocked("too many requests")),
        Err(AskFailure::Busy),
        Ok(pages(&FIVE)),
    ]);
    let vpn = VpnSettings {
        usage: VpnUse::WhenBlocked,
        files: vec!["us".into(), "nl".into()],
        ..VpnSettings::default()
    };
    let found = search(&fake, &SearchSettings::default(), &vpn, &words("riggy")).unwrap();
    assert_eq!(found, pages(&FIVE));
    assert_eq!(*fake.vpns.lock().unwrap(), ["us", "nl"]);
}

#[test]
fn all_engines_are_asked_every_time() {
    let fake = Fake::with([Ok(pages(&FIVE))]).and(Ok(pages(&["https://b", "https://f"])));
    let found = fake.searched(words("riggy")).unwrap();
    // The best of each comes first, and nothing twice.
    let urls: Vec<_> = found.hits.iter().map(|hit| &hit.url[8..]).collect();
    assert_eq!(urls, ["a", "b", "f", "c", "d", "e"]);
    assert_eq!(fake.times(), 2);

    let mut settings = SearchSettings::default();
    settings.set("Qwant", true);
    let fake = Fake::with([Ok(pages(&FIVE))]);
    search(&fake, &settings, &VpnSettings::default(), &words("riggy")).unwrap();
    assert!(fake.asked.lock().unwrap()[0].1.contains(&"qwant".into()));
}

#[test]
fn one_engine_that_fails_does_not_cost_the_pages_of_the_others() {
    let gone = || Err(AskFailure::Other("gone".into()));
    let fake = Fake::with([Ok(pages(&["https://a"]))]).and(gone());
    let found = fake.searched(words("riggy")).unwrap();
    assert_eq!(found.hits, pages(&["https://a"]).hits);
    assert_eq!(found.silent[0].reason, "gone");
    let fake = Fake::with([gone()]).and(Ok(pages(&["https://a"])));
    let found = fake.searched(words("riggy")).unwrap();
    assert_eq!(found.hits, pages(&["https://a"]).hits);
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
        let fake = Fake::with([Ok(pages(&urls))]).and(Ok(Found::default()));
        assert_eq!(fake.searched(query).unwrap(), wanted);
        let asked = fake.asked.lock().unwrap();
        assert_eq!(asked[0].0, words("riggy site:github.com"));
    }
    let folder = Query {
        website: Some("github.com/Santuzius".into()),
        ..words("riggy")
    };
    let fake = Fake::with([Ok(pages(&urls))]).and(Ok(Found::default()));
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
            let fake = Fake::with([Ok(pages(&urls))]).and(Ok(Found::default()));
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
    let mut other = blocked("Suspended: too many requests");
    other.silent[0].engine = "mojeek".into();
    let fake = Fake::with([Ok(blocked("CAPTCHA"))]).and(Ok(other));
    let Err(Fault::Unanswered(reason)) = fake.searched(words("riggy")) else {
        panic!("it is the fault of the engines");
    };
    assert!(reason.contains("about 3 minutes"));
    assert!(
        reason.contains("moment: DuckDuckGo (CAPTCHA), Mojeek ("),
        "{reason}"
    );
    // Nothing found is an answer too.
    let fake = Fake::with([Ok(blocked("parsing error"))]).and(Ok(Found::default()));
    assert_eq!(fake.searched(words("riggy")).unwrap().hits, []);
}

#[test]
fn an_engine_with_a_warning_is_asked_only_in_its_own_way() {
    let mut settings = SearchSettings::default();
    for engine in riggy_domain::search::ENGINES {
        settings.set(engine.name, engine.name == "Startpage");
    }
    let agreed = Query {
        through_vpn: true,
        ..words("riggy")
    };
    // After a block no other way is tried, whatever the user allows for the other engines.
    let mut silent = blocked("CAPTCHA");
    silent.silent[0].engine = "startpage".into();
    for (usage, query) in [
        (VpnUse::Ask, words("riggy")),
        (VpnUse::Ask, agreed),
        (VpnUse::WhenBlocked, words("riggy")),
    ] {
        let fake = Fake::with([Ok(silent.clone())]);
        let fault = search(&fake, &settings, &vpn(usage), &query).unwrap_err();
        let Fault::Unanswered(reason) = fault else {
            panic!("a VPN is not offered for it");
        };
        assert!(reason.contains("Startpage (CAPTCHA)"), "{reason}");
        assert!(!reason.contains("either"), "{reason}");
        assert!(fake.vpns.lock().unwrap().is_empty());
    }
    settings.ways.insert("Startpage".into(), "~/b.conf".into());
    let vpn = vpn(VpnUse::WhenBlocked);
    // It waits for its own VPN, and takes no other.
    let fake = Fake::with([Err(AskFailure::Busy), Ok(pages(&FIVE))]);
    let found = search(&fake, &settings, &vpn, &words("riggy")).unwrap();
    assert_eq!(found, pages(&FIVE));
    assert_eq!(*fake.vpns.lock().unwrap(), ["~/b.conf", "~/b.conf"]);
    let fake = Fake::with([Err("expired".into())]);
    let fault = search(&fake, &settings, &vpn, &words("riggy")).unwrap_err();
    assert!(fault.to_string().contains("\"b\" does not work: expired"));
    assert_eq!(fake.times(), 1);
}

fn vpn(usage: VpnUse) -> VpnSettings {
    VpnSettings {
        files: vec!["~/a.conf".into(), "~/b.conf".into()],
        usage,
        ..VpnSettings::default()
    }
}

fn searched(fake: &Fake, vpn: &VpnSettings, query: &Query) -> Result<Found, Fault> {
    search(fake, &SearchSettings::default(), vpn, query)
}

#[test]
fn a_vpn_reaches_engines_that_block() {
    let agreed = Query {
        through_vpn: true,
        ..words("riggy")
    };
    for (usage, query) in [
        (VpnUse::WhenBlocked, words("riggy")),
        (VpnUse::Ask, agreed.clone()),
    ] {
        let fake = Fake::with([Ok(blocked("CAPTCHA")), Ok(pages(&FIVE))]);
        let found = searched(&fake, &vpn(usage), &query).unwrap();
        assert_eq!(found, pages(&FIVE));
        // Only the one that blocks is asked again, and the other VPN is not needed.
        assert_eq!(fake.asked.lock().unwrap()[1].1, ["duckduckgo"]);
        assert_eq!(*fake.vpns.lock().unwrap(), ["~/a.conf"]);
    }
    // Also if the others have found enough, but then one VPN will do.
    let enough = Found {
        silent: blocked("CAPTCHA").silent,
        ..pages(&FIVE)
    };
    let fake = Fake::with([Ok(enough.clone()), Ok(blocked("CAPTCHA"))]);
    searched(&fake, &vpn(VpnUse::WhenBlocked), &words("riggy")).unwrap();
    assert_eq!(*fake.vpns.lock().unwrap(), ["~/a.conf"]);
    // Not without the user's word.
    let fake = Fake::with([Ok(enough)]);
    searched(&fake, &vpn(VpnUse::Ask), &words("riggy")).unwrap();
    assert_eq!(fake.times(), 1);
    // The user has not chosen any.
    let reason = Fake::default().searched(agreed).unwrap_err();
    assert!(matches!(reason, Fault::Asked(_)));
}

#[test]
fn the_next_vpn_is_tried_when_one_does_not_help() {
    for first in [
        Ok(blocked("CAPTCHA")),
        Ok(blocked("timeout")),
        Err("expired".into()),
    ] {
        let fake = Fake::with([Ok(blocked("CAPTCHA")), first, Ok(pages(&FIVE))]);
        let found = searched(&fake, &vpn(VpnUse::WhenBlocked), &words("riggy")).unwrap();
        assert_eq!(found, pages(&FIVE));
        assert_eq!(*fake.vpns.lock().unwrap(), ["~/a.conf", "~/b.conf"]);
    }
}

#[test]
fn with_a_vpn_for_everything_nothing_is_asked_without_it() {
    let always = vpn(VpnUse::Always);
    let fake = Fake::with([Ok(pages(&FIVE))]);
    searched(&fake, &always, &words("riggy")).unwrap();
    assert_eq!(*fake.vpns.lock().unwrap(), ["~/a.conf"]);
    let told = |answers: [Result<Found, AskFailure>; 2]| {
        let fake = Fake::with(answers);
        let Err(Fault::Unanswered(reason)) = searched(&fake, &always, &words("riggy")) else {
            panic!("nothing works");
        };
        assert_eq!(fake.vpns.lock().unwrap().len(), fake.times());
        reason
    };
    let reason = told([Err("expired".into()), Err(AskFailure::Other("gone".into()))]);
    assert!(reason.contains("\"a\" does not work: expired."), "{reason}");
    assert!(reason.contains("\"b\" does not work: gone."), "{reason}");
    let reason = told([
        Ok(blocked("timeout")),
        Err(AskFailure::Other("gone".into())),
    ]);
    assert!(reason.contains("DuckDuckGo (timeout)"), "{reason}");
    assert!(!reason.contains("minutes"), "{reason}");
}

#[test]
fn the_user_is_asked_before_the_vpn_is_used() {
    let fake = Fake::with([Ok(blocked("CAPTCHA"))]);
    let reason = searched(&fake, &vpn(VpnUse::Ask), &words("riggy")).unwrap_err();
    assert!(matches!(reason, Fault::NeedsVpn(why) if why.contains("DuckDuckGo (CAPTCHA)")));
    assert!(fake.vpns.lock().unwrap().is_empty());
}

#[test]
fn a_vpn_that_does_not_help_is_named() {
    let fake = Fake::with([
        Ok(blocked("CAPTCHA")),
        Ok(blocked("timeout")),
        Err("no file".into()),
    ]);
    let vpn = vpn(VpnUse::WhenBlocked);
    let Err(Fault::Unanswered(reason)) = searched(&fake, &vpn, &words("riggy")) else {
        panic!("it is the fault of the engines");
    };
    for told in [
        "DuckDuckGo (CAPTCHA)",
        "through the user's VPN either.",
        "\"b\" does not work: no file.",
        "about 10 minutes",
    ] {
        assert!(reason.contains(told), "{reason}");
    }
}

#[test]
fn a_search_that_cannot_work_says_why() {
    let fake = Fake::with([Err("SearXNG is not installed".into())])
        .and(Err("SearXNG is not installed".into()));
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
    let reason = search(&fake, &settings, &VpnSettings::default(), &words("riggy")).unwrap_err();
    assert!(matches!(reason, Fault::Asked(why) if why.contains("switched off")));
    assert_eq!(fake.times(), 2);
}
