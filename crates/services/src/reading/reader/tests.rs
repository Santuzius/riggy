use std::sync::atomic::{AtomicUsize, Ordering};

use riggy_domain::reading::{Content, Manners};
use riggy_domain::vpn::NO_FILES_IN_ALWAYS;

use super::ways::file;
use super::*;

/// A website that counts how often it is asked. At an address with `check` it asks who is there, with `wall` the agent browser too. One with `gate`, `refused` or `silent` lets in only whoever comes through a VPN. It also keeps the ways.
#[derive(Default)]
struct FakeWeb(Arc<AtomicUsize>, Arc<Mutex<Vec<String>>>);

impl WebPages for FakeWeb {
    fn manners(&self, address: &str) -> Manners {
        let is_slow = address.contains("slow");
        Manners {
            shared_by: is_slow.then(|| "Slow".into()),
            in_agent_browser: address.contains("slow.org/signed"),
            ..Manners::default()
        }
    }

    fn load(&self, visit: &Visit) -> Result<Loaded, Failure> {
        let times = self.0.fetch_add(1, Ordering::Relaxed);
        let &Visit { address, pages, .. } = visit;
        let way = match visit.agent_browser {
            Some(_) => "agent browser".into(),
            None => file(visit.way),
        };
        self.1.lock().unwrap().push(way.clone());
        if way == "dead" {
            return Err(Failure::Vpn("it has expired".into()));
        }
        if address.contains("silent-all") || (address.contains("silent") && way.is_empty()) {
            return Err(Failure::Silent("ERR_TIMED_OUT".into()));
        }
        if address.contains("missing") {
            return Err(Failure::Other("ERR_NAME_NOT_RESOLVED".into()));
        }
        let is_known = visit.agent_browser.is_some();
        if !is_known && address.contains("binary-denied") {
            return Err(Failure::Refused(403));
        }
        let asks = address.contains("wall")
            || (address.contains("check") && !is_known)
            || (address.contains("gate") && way.is_empty());
        Ok(Loaded {
            address: address.into(),
            title: if asks { "Just a moment..." } else { "A" }.into(),
            status: match way.as_str() {
                _ if address.contains("often") => 429,
                _ if !is_known && address.contains("denied") => 451,
                "" if address.contains("refused") => 403,
                _ => 200,
            },
            content: if asks {
                Content::Sections {
                    sections: Vec::new(),
                    own_version: None,
                }
            } else {
                Content::Pdf(vec![
                    format!("{times} C++ and {pages}"),
                    "word\n".repeat(9_000),
                ])
            },
            notes: Vec::new(),
        })
    }

    fn pictures(&self, visit: &Visit) -> Result<Pictures, Failure> {
        self.0.fetch_add(1, Ordering::Relaxed);
        Ok(Pictures {
            address: visit.address.into(),
            title: String::new(),
            status: 200,
            parts: vec![vec![1]],
            all: 1,
        })
    }
}

fn reader() -> (Reader, Arc<AtomicUsize>, Settings) {
    let times = Arc::<AtomicUsize>::default();
    let mut settings = Settings::default();
    settings.reading.pause = 0;
    let web = Box::new(FakeWeb(times.clone(), Arc::default()));
    (Reader::new(web, "de".into()), times, settings)
}

fn at(address: &str) -> Wanted {
    Wanted {
        address: address.into(),
        ..Wanted::default()
    }
}

#[test]
fn always_uses_the_agent_browser_only_for_an_explicit_named_read() {
    let web = FakeWeb::default();
    let tried = web.1.clone();
    let reader = Reader::new(Box::new(web), "en".into());
    let mut settings = Settings::default();
    settings.reading.pause = 0;
    settings.vpn.usage = VpnUse::Always;
    settings.vpn.files.push("us".into());
    settings
        .vpn
        .signed_in
        .insert("example.org".into(), "us".into());
    let wanted = Wanted {
        agent_browser: true,
        ..at("https://child.example.org/a")
    };
    reader
        .page(&at(&wanted.address), &|| settings.clone())
        .unwrap();
    reader.page(&wanted, &|| settings.clone()).unwrap();
    assert_eq!(*tried.lock().unwrap(), ["us", "agent browser"]);

    let other = Wanted {
        address: "https://other.example/a".into(),
        ..wanted.clone()
    };
    let failed =
        |wanted, settings: &Settings| reader.page(wanted, &|| settings.clone()).err().unwrap();
    assert!(failed(&other, &settings).contains("Always"));
    settings.vpn.files.clear();
    assert!(failed(&wanted, &settings).contains("choose a VPN"));
    assert_eq!(tried.lock().unwrap().len(), 2);
}

#[test]
fn a_page_is_loaded_once_for_all_its_parts() {
    let (reader, times, settings) = reader();
    let page = reader
        .page(&at("https://a.org/b"), &|| settings.clone())
        .unwrap();
    let first = page.part(1);
    assert!(first.content.starts_with("## Page 1\n\n0 C++ and 1"));
    assert_eq!((first.number, first.all), (1, 3));
    let again = reader.page(&at("a.org/b#c"), &|| settings.clone()).unwrap();
    assert_eq!(again.part(9).number, 3);
    assert_eq!(times.load(Ordering::Relaxed), 1);
    let anew = Wanted {
        anew: true,
        ..at("https://a.org/b")
    };
    reader.page(&anew, &|| settings.clone()).unwrap();
    let list = Wanted {
        pages: 2,
        ..at("https://a.org/b")
    };
    reader.page(&list, &|| settings.clone()).unwrap();
    reader.pictures(&list, &|| settings.clone()).unwrap();
    reader.pictures(&list, &|| settings.clone()).unwrap();
    assert_eq!(times.load(Ordering::Relaxed), 4);
}

#[test]
fn words_are_found_even_if_they_are_no_pattern() {
    let (reader, _, settings) = reader();
    let page = reader
        .page(&at("https://a.org"), &|| settings.clone())
        .unwrap();
    assert!(page.lines("c++").unwrap().contains("0 C++ and 1"));
    assert!(page.lines(r"and \d").unwrap().contains("0 C++ and 1"));
    assert_eq!(page.lines("nowhere"), None);
}

#[test]
fn only_websites_are_read() {
    let (reader, times, settings) = reader();
    for address in [
        "file:///etc/passwd",
        "about:blank",
        "word",
        "",
        "https://a b",
        "L1",
    ] {
        assert!(
            reader.page(&at(address), &|| settings.clone()).is_err(),
            "{address}"
        );
    }
    assert_eq!(times.load(Ordering::Relaxed), 0);
}

#[test]
fn a_failure_is_not_kept() {
    let (reader, times, settings) = reader();
    for _ in 0..2 {
        let fault = reader.page(&at("https://a.org/missing"), &|| settings.clone());
        assert_eq!(
            fault.unwrap_err(),
            "https://a.org/missing could not be read: ERR_NAME_NOT_RESOLVED."
        );
    }
    assert_eq!(times.load(Ordering::Relaxed), 2);
}

#[test]
fn a_website_that_asks_for_humans_is_read_in_the_agent_browser() {
    let (reader, times, settings) = reader();
    let page = reader
        .page(&at("https://a.org/check"), &|| settings.clone())
        .unwrap();
    assert!(page.notes[0].starts_with("Read in the agent browser"));
    assert_eq!(times.load(Ordering::Relaxed), 2);
    // The next page of this website opens there at once.
    reader
        .page(&at("https://a.org/check2"), &|| settings.clone())
        .unwrap();
    assert_eq!(times.load(Ordering::Relaxed), 3);
    let wall = reader.page(&at("https://b.org/wall"), &|| settings.clone());
    assert!(wall.unwrap_err().contains("`show_page`"));
}

/// Reads these addresses one after the other. Returns the last answer, and the ways that were tried for it.
fn ways(usage: VpnUse, agreed: bool, addresses: &[&str]) -> (Result<Vec<String>, String>, String) {
    let web = FakeWeb::default();
    let tried = web.1.clone();
    let reader = Reader::new(Box::new(web), "de".into());
    let mut settings = Settings::default();
    settings.reading.pause = 0;
    settings.vpn.files = ["dead", "us", "nl"].map(Into::into).into();
    settings.vpn.usage = usage;
    let mut last = Err(String::new());
    for address in addresses {
        tried.lock().unwrap().clear();
        let wanted = Wanted {
            through_vpn: agreed,
            ..at(address)
        };
        last = reader.page(&wanted, &|| settings.clone());
    }
    let tried = tried.lock().unwrap().join(", ");
    (last.map(|page| page.notes.clone()), tried)
}

#[test]
fn a_website_that_blocks_this_computer_is_read_through_a_vpn() {
    use VpnUse::{Always, Ask, WhenBlocked};
    let (notes, tried) = ways(WhenBlocked, false, &["a.org"]);
    assert_eq!((notes.unwrap().len(), &*tried), (1, ""));
    for blocked in ["a.org/refused", "a.org/silent", "a.org/gate"] {
        let (notes, tried) = ways(WhenBlocked, false, &[blocked]);
        assert!(notes.unwrap()[0].contains("VPN \"us\""));
        assert_eq!(tried, ", dead, us");
        // That is remembered for the whole website.
        let (_, tried) = ways(WhenBlocked, false, &[blocked, "a.org/other"]);
        assert_eq!(tried, "dead, us");
        // Another website is a new case.
        let (_, tried) = ways(WhenBlocked, false, &[blocked, "b.org"]);
        assert_eq!(tried, "");
    }
    // The agent browser comes last.
    let (reason, tried) = ways(WhenBlocked, false, &["a.org/wall"]);
    assert_eq!(tried, ", dead, us, nl, agent browser");
    let reason = reason.unwrap_err();
    assert!(reason.contains("`show_page`") && reason.contains("VPN \"dead\" does not work"));
    // Whoever asks to slow down gets that.
    let (reason, tried) = ways(WhenBlocked, false, &["a.org/often"]);
    assert!(reason.unwrap_err().contains("asked too often"));
    assert_eq!(tried, "");

    let (notes, tried) = ways(Ask, false, &["a.org/refused"]);
    assert!(notes.unwrap().concat().contains("agent browser"));
    assert_eq!(tried, ", agent browser");
    let (reason, _) = ways(Ask, false, &["a.org/silent"]);
    assert!(reason.unwrap_err().contains("`through_vpn: true`"));
    let (_, tried) = ways(Ask, true, &["a.org/refused"]);
    assert_eq!(tried, ", dead, us");

    let (notes, tried) = ways(Always, false, &["a.org"]);
    assert_eq!((notes.is_ok(), &*tried), (true, "dead, us"));
    let (reason, tried) = ways(Always, false, &["a.org/wall"]);
    assert!(reason.unwrap_err().contains("only through a VPN"));
    assert_eq!(tried, "dead, us, nl");
    // No VPN leads to computers nearby.
    let (notes, tried) = ways(Always, false, &["http://localhost:80/a"]);
    assert_eq!((notes.is_ok(), &*tried), (true, ""));
    for address in [
        "https:evil.org",
        "https://evil.org\\@localhost",
        "134744072",
    ] {
        assert!(!is_near(&host(address)), "{address}");
    }
}

#[test]
fn always_without_files_reads_only_near_addresses() {
    let (reader, times, mut settings) = reader();
    settings.vpn.usage = VpnUse::Always;
    let present = || settings.clone();
    let wanted = at("https://a.org");
    assert_eq!(
        reader.page(&wanted, &present).unwrap_err(),
        NO_FILES_IN_ALWAYS
    );
    assert!(reader.pictures(&wanted, &present).is_err());
    assert_eq!(times.load(Ordering::Relaxed), 0);
    reader.page(&at("http://localhost/"), &present).unwrap();
    assert_eq!(times.load(Ordering::Relaxed), 1);
}

#[test]
fn a_queued_read_uses_the_vpn_choice_in_place_when_its_turn_comes() {
    let (reader, times, settings) = reader();
    let settings = Mutex::new(settings);
    let given = AtomicUsize::new(0);
    let (snapshot, taken) = std::sync::mpsc::channel();
    let present = || {
        let value = settings.lock().unwrap().clone();
        if given.fetch_add(1, Ordering::Relaxed) == 1 {
            snapshot.send(()).unwrap();
        }
        value
    };
    let address = "https://slow.org/queued";
    std::thread::scope(|scope| {
        let read = reader
            .turns
            .take(address, &reader.web.manners(address), || {
                let read = scope.spawn(|| reader.page(&at(address), &present));
                taken.recv_timeout(Duration::from_secs(2)).unwrap();
                settings.lock().unwrap().vpn.usage = VpnUse::Always;
                read
            });
        assert_eq!(read.join().unwrap().unwrap_err(), NO_FILES_IN_ALWAYS);
    });
    assert_eq!(times.load(Ordering::Relaxed), 0);
}

#[test]
fn the_agent_browser_comes_after_refusals_and_stays_out_after_silence() {
    for path in ["denied", "binary-denied"] {
        let (notes, tried) = ways(VpnUse::WhenBlocked, false, &[&format!("a.org/{path}")]);
        assert!(notes.unwrap().concat().contains("agent browser"));
        assert_eq!(tried, ", dead, us, nl, agent browser");
    }
    let (_, tried) = ways(VpnUse::WhenBlocked, false, &["a.org/denied", "a.org/other"]);
    assert_eq!(tried, "dead, agent browser");
    let (_, tried) = ways(VpnUse::Always, false, &["a.org/denied"]);
    assert_eq!(tried, "dead, us, nl");
    let (answer, tried) = ways(VpnUse::WhenBlocked, false, &["a.org/silent-all"]);
    assert!(answer.unwrap_err().contains("ERR_TIMED_OUT"));
    assert_eq!(tried, ", dead, us, nl");
    let (answer, tried) = ways(VpnUse::WhenBlocked, false, &["a.org/missing"]);
    assert!(answer.unwrap_err().contains("ERR_NAME_NOT_RESOLVED"));
    assert_eq!(tried, "");
}

#[test]
fn a_public_website_that_returns_429_is_left_alone_on_all_routes() {
    let web = FakeWeb::default();
    let calls = web.0.clone();
    let reader = Reader::new(Box::new(web), "de".into());
    let mut settings = Settings::default();
    settings.reading.pause = 0;
    settings.vpn.usage = VpnUse::WhenBlocked;
    settings.vpn.files = vec!["us".into()];
    let present = || settings.clone();
    for address in ["a.org/often-check", "a.org/other"] {
        let result = reader.page(&at(address), &present);
        assert!(result.unwrap_err().contains("asked too often"));
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn a_website_that_was_asked_too_often_is_left_alone() {
    let (reader, times, settings) = reader();
    let fault = reader.page(&at("https://slow.org/often"), &|| settings.clone());
    assert!(fault.unwrap_err().contains("asked too often"));
    // All that share their turns with it are left alone, too.
    let other = reader.page(&at("https://slow.at/b"), &|| settings.clone());
    assert!(other.unwrap_err().contains("asked too often"));
    assert_eq!(times.load(Ordering::Relaxed), 1);
    reader
        .page(&at("https://a.org/b"), &|| settings.clone())
        .unwrap();
}

#[test]
fn what_an_agent_opens_itself_waits_for_its_turn_too() {
    let (reader, _, mut settings) = reader();
    settings.reading.pause = 1;
    let start = Instant::now();
    reader
        .wait_for_turn(&["https://a.org/b", "https://c.org"], &settings)
        .unwrap();
    assert!(start.elapsed() < Duration::from_millis(500));
    reader
        .wait_for_turn(&["https://a.org/d"], &settings)
        .unwrap();
    assert!(start.elapsed() > Duration::from_millis(900));
    let both = ["https://slow.org/a", "https://slow.at/b"];
    assert!(reader.wait_for_turn(&both, &settings).is_err());
    let _ = reader.page(&at("https://slow.org/often"), &|| settings.clone());
    assert!(reader.wait_for_turn(&both[..1], &settings).is_err());
}

#[test]
fn some_pages_open_only_in_the_agent_browser() {
    let (reader, times, settings) = reader();
    let page = reader.page(&at("https://slow.org/signed-check"), &|| settings.clone());
    assert!(page.unwrap().notes[0].starts_with("Read in the agent browser"));
    assert_eq!(times.load(Ordering::Relaxed), 1);
}

#[test]
fn a_website_gets_one_page_after_the_other() {
    let turns = Turns::default();
    let pause = Duration::from_millis(60);
    let took = |address: &str, shared_by: Option<&str>| {
        let manners = Manners {
            shared_by: shared_by.map(Into::into),
            pause,
            ..Manners::default()
        };
        let start = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| turns.take(address, &manners, || std::thread::sleep(pause)));
            }
        });
        start.elapsed()
    };
    let several = took("https://www.a.org/b", None);
    assert!(several >= 3 * pause && several < 5 * pause, "{several:?}");
    let start = Instant::now();
    turns.take("https://b.org", &Manners::default(), || ());
    assert!(start.elapsed() < pause);
    // One after the other, with the pause in between.
    assert!(took("https://c.org", Some("C")) >= 5 * pause);
}

#[test]
fn a_website_has_one_name() {
    for (address, name) in [
        ("https://www.example.org:8080/a", "example.org"),
        ("http://user@shop.example.co.uk?b", "example.co.uk"),
        ("https://127.0.0.1/a", "127.0.0.1"),
        ("localhost", "localhost"),
        ("HTTPS://de.Wikipedia.org", "wikipedia.org"),
    ] {
        assert_eq!(website(address), name);
    }
}

#[test]
fn a_link_on_a_page_becomes_a_whole_address() {
    let page = "https://a.org/b/c";
    assert_eq!(absolute(page, "/d?e"), "https://a.org/d?e");
    assert_eq!(absolute(page, "//f.org/g"), "https://f.org/g");
    assert_eq!(absolute(page, "https://h.org"), "https://h.org");
}
