//! Reading pages for all agents: each is loaded once and kept for a while, and no website gets several pages at once.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use riggy_domain::ports::WebPages;
use riggy_domain::reading::{Loaded, Manners, Pictures, Visit};
use riggy_domain::settings::Settings;

use super::links::LinkKeys;
use super::page::{Page, is_check, is_check_title, page};
use super::parts::{matching_lines, parts};

/// How long a page is kept.
const KEPT: Duration = Duration::from_secs(10 * 60);
/// How many pages are kept at most.
const MOST_KEPT: usize = 40;
/// How long a part of a text is, in characters.
const PART: usize = 20_000;
/// How many pages of a list are read at once.
pub const MOST_PAGES: u32 = 20;

/// How long nobody asks a website again that has said that it was too often.
const BANNED: Duration = Duration::from_secs(10 * 60);
/// The answer of a website that was asked too often.
const TOO_MANY: u16 = 429;

/// What an agent wants to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// An address, or the key of one that an earlier text has given.
    pub address: String,
    /// How many pages of the list that begins there; 0 is the same as 1.
    pub pages: u32,
    /// Not the kept one.
    pub anew: bool,
}

/// A part of something, counted from 1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part<T> {
    pub content: T,
    pub number: usize,
    pub all: usize,
}

/// What is kept, or being loaded by whoever holds the lock.
type Place<T> = Arc<Mutex<Option<Arc<T>>>>;

/// Things by their key, each for a while.
struct Shelf<T>(Mutex<Vec<(String, Instant, Place<T>)>>);

impl<T> Default for Shelf<T> {
    fn default() -> Self {
        Self(Mutex::default())
    }
}

impl<T> Shelf<T> {
    /// What is kept under this key, or else what `load` returns. Whoever wants the same meanwhile waits for it.
    fn kept(
        &self,
        key: &str,
        anew: bool,
        load: impl FnOnce() -> Result<T, String>,
    ) -> Result<Arc<T>, String> {
        let place = {
            let mut places = self.0.lock().unwrap();
            places.retain(|(name, since, _)| since.elapsed() < KEPT && !(anew && name == key));
            match places.iter().find(|(name, ..)| name == key) {
                Some((.., place)) => place.clone(),
                None => {
                    if places.len() >= MOST_KEPT {
                        places.remove(0);
                    }
                    let place = Place::default();
                    places.push((key.into(), Instant::now(), place.clone()));
                    place
                }
            }
        };
        let mut content = place.lock().unwrap();
        if let Some(content) = content.as_ref() {
            return Ok(content.clone());
        }
        // A failure is not kept, so the next one tries again.
        let loaded = Arc::new(load()?);
        *content = Some(loaded.clone());
        Ok(loaded)
    }
}

/// When each website may be asked again.
#[derive(Default)]
pub struct Turns {
    next: Mutex<HashMap<String, Instant>>,
    /// Those that want one page at a time, and when the last one was read.
    one_by_one: Mutex<HashMap<String, Arc<Mutex<Option<Instant>>>>>,
}

impl Turns {
    /// Does this when it is the turn of this address: between two pages of a website lies a pause, whoever reads them.
    pub fn take<T>(&self, address: &str, manners: &Manners, work: impl FnOnce() -> T) -> T {
        let Some(name) = &manners.shared_by else {
            self.wait(&website(address), manners.pause);
            return work();
        };
        let queue = {
            let mut queues = self.one_by_one.lock().unwrap();
            queues.entry(name.clone()).or_default().clone()
        };
        let mut last = queue.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(last) = *last {
            std::thread::sleep(manners.pause.saturating_sub(last.elapsed()));
        }
        let result = work();
        *last = Some(Instant::now());
        result
    }

    fn wait(&self, website: &str, pause: Duration) {
        let turn = {
            let mut turns = self.next.lock().unwrap();
            let now = Instant::now();
            turns.retain(|_, next| *next > now);
            let turn = turns.get(website).copied().unwrap_or(now);
            turns.insert(website.into(), turn + pause);
            turn
        };
        std::thread::sleep(turn.saturating_duration_since(Instant::now()));
    }
}

/// The name of the website in an address, without what stands in front of it: "example.org" for "https://www.example.org/a".
fn website(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit('@').next().unwrap_or_default();
    let host = host.to_ascii_lowercase();
    let host = host.split(':').next().unwrap_or_default();
    let labels: Vec<_> = host.split('.').collect();
    let is_number = |label: &&str| label.bytes().all(|byte| byte.is_ascii_digit());
    if labels.last().is_some_and(is_number) {
        return host.into();
    }
    // "example.co.uk" has one more.
    let wanted = match labels.as_slice() {
        [.., second, last] if second.len() <= 3 && last.len() == 2 => 3,
        _ => 2,
    };
    labels[labels.len().saturating_sub(wanted)..].join(".")
}

pub struct Reader {
    web: Box<dyn WebPages>,
    texts: Shelf<Page>,
    pictures: Shelf<Pictures>,
    keys: Mutex<LinkKeys>,
    turns: Turns,
    /// The websites that have asked whether a human is there, and would only do so again.
    asking: Mutex<HashSet<String>>,
    /// The websites that were asked too often, and when they said so.
    banned: Mutex<HashMap<String, Instant>>,
    /// In which websites are asked to answer, such as `de-DE`.
    language: String,
}

impl Reader {
    pub fn new(web: Box<dyn WebPages>, language: String) -> Self {
        Self {
            web,
            language,
            texts: Shelf::default(),
            pictures: Shelf::default(),
            keys: Mutex::default(),
            turns: Turns::default(),
            asking: Mutex::default(),
            banned: Mutex::default(),
        }
    }

    /// Whether this computer has a browser for it.
    pub fn is_ready(&self) -> bool {
        self.web.is_ready()
    }

    /// The whole address of what an agent wants.
    fn address(&self, wanted: &Wanted) -> Result<String, String> {
        let address = self.keys.lock().unwrap().address(&wanted.address);
        let address = address?;
        let address = address.trim();
        let address = match address.split_once(':') {
            // Nothing but websites is to be read, above all no files of the user.
            Some((scheme, _)) if ["http", "https"].contains(&&*scheme.to_ascii_lowercase()) => {
                address.to_owned()
            }
            _ if !address.contains(':') && address.contains('.') => format!("https://{address}"),
            _ => {
                return Err(format!("{address:?} is no address of a web page."));
            }
        };
        if address.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err(format!("{address:?} has a gap in it."));
        }
        Ok(address)
    }

    fn is_banned(&self, website: &str) -> bool {
        let banned = self.banned.lock().unwrap();
        let since = banned.get(website);
        since.is_some_and(|since| since.elapsed() < BANNED)
    }

    /// Waits until it is the turn of these addresses, which an agent wants to open itself. The error is a sentence for the agent.
    pub fn wait_for_turn(&self, addresses: &[&str], settings: &Settings) -> Result<(), String> {
        let mut shared = HashSet::new();
        for address in addresses {
            let mut manners = self.web.manners(address);
            manners.pause = manners.pause.max(settings.reading.pause());
            if let Some(name) = &manners.shared_by
                && !shared.insert(name.clone())
            {
                return Err(format!(
                    "{name} wants one page at a time. Open each in a call of its own. Nothing was done."
                ));
            }
            let name = manners.shared_by.clone();
            if self.is_banned(&name.unwrap_or_else(|| website(address))) {
                return Err(Trouble::TooOften.told(address));
            }
            self.turns.take(address, &manners, || ());
        }
        Ok(())
    }

    /// What `load` finds at an address, in the agent browser if the website wants to know first whether a human is there. Also whether it was that one.
    fn visited<T>(
        &self,
        address: &str,
        pages: u32,
        settings: &Settings,
        load: impl Fn(&Visit) -> Result<T, String>,
        is_question: impl Fn(&T) -> bool,
        status: impl Fn(&T) -> u16,
    ) -> Result<(T, bool), Trouble> {
        let visit = Visit {
            address,
            pages,
            language: &self.language,
            agent_browser: None,
            is_check: is_check_title,
        };
        let mut manners = self.web.manners(address);
        manners.pause = manners.pause.max(settings.reading.pause());
        let website = website(address);
        // Websites that share their turns share a ban, too.
        let name = manners.shared_by.as_ref().unwrap_or(&website);
        // What is asked for in its turn, unless someone before has got a ban meanwhile.
        let visited = |visit: &Visit| {
            self.turns.take(address, &manners, || {
                if self.is_banned(name) {
                    return Err(Trouble::TooOften);
                }
                let found = load(visit).map_err(Trouble::Other)?;
                let is_last = manners.shared_by.is_some() || visit.agent_browser.is_some();
                if status(&found) == TOO_MANY && is_last {
                    self.banned
                        .lock()
                        .unwrap()
                        .insert(name.clone(), Instant::now());
                    return Err(Trouble::TooOften);
                }
                Ok(found)
            })
        };
        if !manners.in_agent_browser && !self.asking.lock().unwrap().contains(&website) {
            let found = visited(&visit)?;
            // Some also say that it was too often when they only want to know who is there.
            if !is_question(&found) {
                if status(&found) == TOO_MANY {
                    return Err(Trouble::TooOften);
                }
                return Ok((found, false));
            }
            // Of a website with a plugin that plugin says which pages are like that.
            if manners.shared_by.is_none() {
                self.asking.lock().unwrap().insert(website.clone());
            }
        }
        let agent_browser = Some(&settings.browser);
        let found = visited(&Visit {
            agent_browser,
            ..visit
        });
        let found = match found {
            Err(Trouble::Other(reason)) => Err(reason),
            Err(trouble) => return Err(trouble),
            Ok(found) => Ok(found),
        };
        match found {
            Ok(found) if !is_question(&found) => Ok((found, true)),
            Ok(_) => Err(Trouble::Check),
            Err(reason) => Err(Trouble::AgentBrowser(reason)),
        }
    }

    /// The page as text.
    pub fn page(&self, wanted: &Wanted, settings: &Settings) -> Result<Arc<Page>, String> {
        let address = self.address(wanted)?;
        let pages = wanted.pages.clamp(1, MOST_PAGES);
        // What follows a `#` is only a place on the page, except in apps that keep their own address there.
        let place = address.split_once('#').map_or("", |(_, place)| place);
        let known = if place.contains('/') {
            &address
        } else {
            address.split('#').next().unwrap_or_default()
        };
        let key = format!("{pages} {known}");
        self.texts.kept(&key, wanted.anew, || {
            let load = |visit: &Visit| self.web.load(visit);
            let status = |loaded: &Loaded| loaded.status;
            let (mut loaded, by_agent) = self
                .visited(&address, pages, settings, load, is_check, status)
                .map_err(|trouble| trouble.told(&address))?;
            if by_agent {
                let note = "read in the agent browser, since the website asks others whether a human is there";
                loaded.notes.insert(0, note.into());
            }
            let base = loaded.address.clone();
            let mut keys = self.keys.lock().unwrap();
            Ok(page(loaded, &mut keys, &|address| absolute(&base, address)))
        })
    }

    /// The page as pictures.
    pub fn pictures(&self, wanted: &Wanted, settings: &Settings) -> Result<Arc<Pictures>, String> {
        let address = self.address(wanted)?;
        self.pictures.kept(&address, wanted.anew, || {
            let load = |visit: &Visit| self.web.pictures(visit);
            let is_question = |pictures: &Pictures| is_check_title(&pictures.title);
            let status = |pictures: &Pictures| pictures.status;
            self.visited(&address, 1, settings, load, is_question, status)
                .map(|(pictures, _)| pictures)
                .map_err(|trouble| trouble.told(&address))
        })
    }
}

/// Why a page could not be read.
enum Trouble {
    /// It asks in the agent browser too.
    Check,
    /// It lets in only the agent browser, where it could not be read for this reason.
    AgentBrowser(String),
    /// It was asked too often.
    TooOften,
    Other(String),
}

impl Trouble {
    /// A sentence for the agent.
    fn told(self, address: &str) -> String {
        const ASKS: &str = "asks for a proof that a human is there";
        match self {
            Self::Check => format!(
                "{address} {ASKS}, in the agent browser too. Show it to the user with `show_page` and the reason `check`, and read it again when they say that it is done."
            ),
            Self::AgentBrowser(reason) => format!(
                "{address} {ASKS}, and it could not be read in the agent browser, which might get in: {reason}."
            ),
            Self::TooOften => format!(
                "{address} could not be read: this website says that it was asked too often. Leave it alone for the next {} minutes, with every other tool, too. Go on without it, and tell the user.",
                BANNED.as_secs() / 60
            ),
            Self::Other(reason) => format!("{address} could not be read: {reason}."),
        }
    }
}

impl Page {
    /// A part of the text; the last one if there are not so many.
    pub fn part(&self, number: usize) -> Part<&str> {
        let parts = parts(&self.body, PART);
        let number = number.clamp(1, parts.len());
        Part {
            content: &self.body[parts[number - 1].clone()],
            number,
            all: parts.len(),
        }
    }

    /// The lines with these words, or with what fits them as a pattern, from everything on the page. None if there is no such line.
    pub fn lines(&self, words: &str) -> Option<String> {
        let everything = self.whole.as_ref().unwrap_or(&self.body);
        let pattern = matching_lines(everything, words, 0);
        // Words such as "C++" are no pattern.
        let lines = pattern.or_else(|_| matching_lines(everything, &regex::escape(words), 0));
        // Headings of frames and pages stand there in any case.
        lines.ok().filter(|lines| {
            let mut lines = lines.lines();
            lines.any(|line| {
                line != "…" && !line.starts_with("## Page ") && !line.starts_with("## Frame ")
            })
        })
    }
}

/// An address on a page as a whole one. Only what such addresses look like is made whole, since the browser has done the rest already.
fn absolute(page: &str, address: &str) -> String {
    let Some((scheme, rest)) = page.split_once("://") else {
        return address.into();
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if let Some(rest) = address.strip_prefix("//") {
        format!("{scheme}://{rest}")
    } else if address.starts_with('/') {
        format!("{scheme}://{host}{address}")
    } else {
        address.into()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use riggy_domain::reading::Content;

    use super::*;

    /// A website that counts how often it is asked. At an address with `check` it asks who is there, with `wall` the agent browser too.
    struct FakeWeb(Arc<AtomicUsize>);

    impl WebPages for FakeWeb {
        fn is_ready(&self) -> bool {
            true
        }

        fn manners(&self, address: &str) -> Manners {
            let is_slow = address.contains("slow");
            Manners {
                shared_by: is_slow.then(|| "Slow".into()),
                in_agent_browser: address.contains("slow.org/signed"),
                ..Manners::default()
            }
        }

        fn load(&self, visit: &Visit) -> Result<Loaded, String> {
            let times = self.0.fetch_add(1, Ordering::Relaxed);
            let &Visit { address, pages, .. } = visit;
            if address.contains("missing") {
                return Err("ERR_NAME_NOT_RESOLVED".into());
            }
            let is_known = visit.agent_browser.is_some();
            let asks = address.contains("wall") || (address.contains("check") && !is_known);
            Ok(Loaded {
                address: address.into(),
                title: if asks { "Just a moment..." } else { "A" }.into(),
                status: if address.contains("often") { 429 } else { 200 },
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

        fn pictures(&self, visit: &Visit) -> Result<Pictures, String> {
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
        let web = Box::new(FakeWeb(times.clone()));
        (Reader::new(web, "de".into()), times, settings)
    }

    fn at(address: &str) -> Wanted {
        Wanted {
            address: address.into(),
            ..Wanted::default()
        }
    }

    #[test]
    fn a_page_is_loaded_once_for_all_its_parts() {
        let (reader, times, settings) = reader();
        let page = reader.page(&at("https://a.org/b"), &settings).unwrap();
        let first = page.part(1);
        assert!(first.content.starts_with("## Page 1\n\n0 C++ and 1"));
        assert_eq!((first.number, first.all), (1, 3));
        let again = reader.page(&at("a.org/b#c"), &settings).unwrap();
        assert_eq!(again.part(9).number, 3);
        assert_eq!(times.load(Ordering::Relaxed), 1);
        let anew = Wanted {
            anew: true,
            ..at("https://a.org/b")
        };
        reader.page(&anew, &settings).unwrap();
        let list = Wanted {
            pages: 2,
            ..at("https://a.org/b")
        };
        reader.page(&list, &settings).unwrap();
        reader.pictures(&list, &settings).unwrap();
        reader.pictures(&list, &settings).unwrap();
        assert_eq!(times.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn words_are_found_even_if_they_are_no_pattern() {
        let (reader, _, settings) = reader();
        let page = reader.page(&at("https://a.org"), &settings).unwrap();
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
            assert!(reader.page(&at(address), &settings).is_err(), "{address}");
        }
        assert_eq!(times.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn a_failure_is_not_kept() {
        let (reader, times, settings) = reader();
        for _ in 0..2 {
            let fault = reader.page(&at("https://a.org/missing"), &settings);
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
        let page = reader.page(&at("https://a.org/check"), &settings).unwrap();
        assert!(page.notes[0].starts_with("Read in the agent browser"));
        assert_eq!(times.load(Ordering::Relaxed), 2);
        // The next page of this website opens there at once.
        reader.page(&at("https://a.org/check2"), &settings).unwrap();
        assert_eq!(times.load(Ordering::Relaxed), 3);
        let wall = reader.page(&at("https://b.org/wall"), &settings);
        assert!(wall.unwrap_err().contains("`show_page`"));
    }

    #[test]
    fn a_website_that_was_asked_too_often_is_left_alone() {
        let (reader, times, settings) = reader();
        let fault = reader.page(&at("https://slow.org/often"), &settings);
        assert!(fault.unwrap_err().contains("asked too often"));
        // All that share their turns with it are left alone, too.
        let other = reader.page(&at("https://slow.at/b"), &settings);
        assert!(other.unwrap_err().contains("asked too often"));
        assert_eq!(times.load(Ordering::Relaxed), 1);
        reader.page(&at("https://a.org/b"), &settings).unwrap();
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
        let _ = reader.page(&at("https://slow.org/often"), &settings);
        assert!(reader.wait_for_turn(&both[..1], &settings).is_err());
    }

    #[test]
    fn some_pages_open_only_in_the_agent_browser() {
        let (reader, times, settings) = reader();
        let page = reader.page(&at("https://slow.org/signed-check"), &settings);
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
}
