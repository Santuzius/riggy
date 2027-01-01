//! Reading pages for all agents: each is loaded once and kept for a while, and no website gets several pages at once.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use riggy_domain::ports::WebPages;
use riggy_domain::reading::{
    AgentVisit, Failure, Loaded, Manners, Pictures, TOO_MANY, Visit, is_refusal,
};
use riggy_domain::settings::Settings;
use riggy_domain::vpn::{CHOOSE_SIGNED_IN_VPN, NO_FILES_IN_ALWAYS, VpnUse, Way, is_near, vpn_name};
use url::Url;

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
/// How long a way is left out on which a website has asked for a human, or to which it did not answer.
const REMEMBERED: Duration = Duration::from_secs(60 * 60);
/// After this long no further way is begun.
const ENOUGH: Duration = Duration::from_secs(60);
/// For the agent, when the user's VPN could help.
const MAY_ASK: &str = "Maybe the website only blocks this computer. The user has a VPN: ask whether you may read this page through it, and if they agree, read it again with `through_vpn: true`. If you work for another agent, ask that one instead";

/// What an agent wants to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wanted {
    /// An address, or the key of one that an earlier text has given.
    pub address: String,
    /// How many pages of the list that begins there; 0 is the same as 1.
    pub pages: u32,
    /// Not the kept one.
    pub anew: bool,
    /// The user has agreed that it is read through their VPN if the website blocks this computer.
    pub through_vpn: bool,
    /// Open with the user's sign-ins.
    pub agent_browser: bool,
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
    let host = host(address);
    let labels: Vec<_> = host.split('.').collect();
    let is_number = |label: &&str| label.bytes().all(|byte| byte.is_ascii_digit());
    if labels.last().is_some_and(is_number) {
        return host;
    }
    // "example.co.uk" has one more.
    let wanted = match labels.as_slice() {
        [.., second, last] if second.len() <= 3 && last.len() == 2 => 3,
        _ => 2,
    };
    labels[labels.len().saturating_sub(wanted)..].join(".")
}

/// The name of the computer in an address, as a browser understands it; empty if it names none.
fn host(address: &str) -> String {
    let parsed = Url::parse(address).or_else(|_| Url::parse(&format!("https://{address}")));
    let host = parsed.ok().and_then(|url| Some(url.host_str()?.to_owned()));
    host.unwrap_or_default()
}

/// The file of its VPN; empty if it has none.
fn file(way: Way<'_>) -> String {
    match way {
        Way::Direct => String::new(),
        Way::Vpn(file) => file.into(),
    }
}

/// What an agent has to know about a page that was reached in this way.
fn note(way: Way<'_>) -> Option<String> {
    let Way::Vpn(file) = way else {
        return None;
    };
    let name = vpn_name(file);
    Some(format!(
        "read through the user's VPN \"{name}\", so prices and the language may be those of another country"
    ))
}

struct Block {
    since: Instant,
    /// A proof-of-human check or a last refusal. Try other ways until this is forgotten.
    skip: bool,
}

pub struct Reader {
    web: Box<dyn WebPages>,
    texts: Shelf<Page>,
    pictures: Shelf<Pictures>,
    keys: Mutex<LinkKeys>,
    turns: Turns,
    /// The websites that have let nobody in on a way, which is named by the file of its VPN.
    blocked: Mutex<HashMap<(String, String), Block>>,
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
            blocked: Mutex::default(),
            banned: Mutex::default(),
        }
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

    /// Whether this website has blocked this way lately, and then whether to skip it.
    fn is_blocked(&self, website: &str, way: Way<'_>) -> Option<bool> {
        let blocked = self.blocked.lock().unwrap();
        let block = blocked.get(&(website.to_owned(), file(way)));
        let block = block.filter(|block| block.since.elapsed() < REMEMBERED);
        block.map(|block| block.skip)
    }

    fn block<'a>(&self, website: &str, skip: bool, ways: impl IntoIterator<Item = Way<'a>>) {
        let mut blocked = self.blocked.lock().unwrap();
        blocked.retain(|_, block| block.since.elapsed() < REMEMBERED);
        for way in ways {
            let since = Instant::now();
            blocked.insert((website.to_owned(), file(way)), Block { since, skip });
        }
    }

    /// What `load` finds at the address of a page, on the first way that leads there: directly, through the user's VPNs and in the agent browser, as far as the user allows it. Also a note on that way. The error is made of sentences for the agent.
    fn visited<T>(
        &self,
        wanted: &Wanted,
        present: &dyn Fn() -> Settings,
        load: impl Fn(&Visit) -> Result<T, Failure>,
        is_question: impl Fn(&T) -> bool,
        status: impl Fn(&T) -> u16,
    ) -> Result<(T, Option<String>), String> {
        let address = &*wanted.address;
        let is_near = is_near(&host(address));
        let website = website(address);
        let start = Instant::now();
        'settings: loop {
            let settings = present();
            let files = settings.vpn.files();
            let is_always = settings.vpn.usage == VpnUse::Always;
            check_vpn(wanted, &settings)?;
            let visit = Visit {
                address,
                pages: wanted.pages,
                language: &self.language,
                agent_browser: None,
                way: Way::Direct,
                local_vpns: (is_near && is_always).then_some(files.as_slice()),
                is_check: is_check_title,
            };
            let mut manners = self.web.manners(address);
            manners.pause = manners.pause.max(settings.reading.pause());
            // Websites that share their turns share a ban, too.
            let name = manners.shared_by.as_ref().unwrap_or(&website);
            let visited = |visit: &Visit| {
                self.turns.take(address, &manners, || {
                    let now = present();
                    if now.vpn != settings.vpn
                        || now.browser != settings.browser
                        || now.reading.pause != settings.reading.pause
                    {
                        return None;
                    }
                    Some((|| {
                        if self.is_banned(name) {
                            return Err(Trouble::TooOften);
                        }
                        match load(visit) {
                            Ok(found) if status(&found) != TOO_MANY => Ok(found),
                            Ok(_) | Err(Failure::TooOften) => {
                                self.banned
                                    .lock()
                                    .unwrap()
                                    .insert(name.clone(), Instant::now());
                                Err(Trouble::TooOften)
                            }
                            Err(failure) => Err(Trouble::Failure(failure)),
                        }
                    })())
                })
            };
            let mut ways = if wanted.agent_browser {
                Vec::new()
            } else if is_near {
                vec![Way::Direct]
            } else {
                settings.vpn.ways(wanted.through_vpn)
            };
            // What has not worked lately comes last.
            ways.sort_by_key(|&way| self.is_blocked(&website, way) == Some(false));
            let can_ask = settings.vpn.usage == VpnUse::Ask
                && !wanted.through_vpn
                && !files.is_empty()
                && !is_near;
            let mut asks = false;
            let mut finished = true;
            let mut failed = Vec::new();
            // What the website shows to those that it refuses.
            let mut refusal = None;
            let mut refused_status = None;
            let mut silence = None;
            let mut broken = Vec::new();
            for way in ways {
                if manners.in_agent_browser || start.elapsed() > ENOUGH {
                    finished = false;
                    break;
                }
                if self.is_blocked(&website, way) == Some(true) {
                    asks = true;
                    continue;
                }
                let Some(found) = visited(&Visit { way, ..visit }) else {
                    continue 'settings;
                };
                match found {
                    Ok(found) if is_question(&found) => {
                        asks = true;
                        // Of a website with a plugin that plugin says which pages are like that.
                        if manners.shared_by.is_none() {
                            self.block(&website, true, [way]);
                        }
                    }
                    Ok(found) if is_refusal(status(&found)) => {
                        failed.push(way);
                        refusal.get_or_insert((found, way));
                    }
                    Ok(found) => {
                        self.block(&website, false, failed);
                        return Ok((found, note(way)));
                    }
                    Err(Trouble::Failure(Failure::Vpn(reason))) => {
                        if let Way::Vpn(file) = way {
                            let name = vpn_name(file);
                            broken.push(format!(
                                " The user's VPN \"{name}\" does not work: {reason}."
                            ));
                        }
                    }
                    Err(Trouble::Failure(Failure::Refused(status))) => {
                        failed.push(way);
                        refused_status.get_or_insert(status);
                    }
                    Err(Trouble::Failure(Failure::Silent(reason))) => {
                        failed.push(way);
                        silence.get_or_insert(reason);
                    }
                    // Nobody else would get further.
                    Err(trouble) => return Err(trouble.told(address) + &broken.concat()),
                }
            }
            let refused =
                finished && (refusal.is_some() || refused_status.is_some()) && silence.is_none();
            self.block(&website, refused && manners.shared_by.is_none(), failed);
            let trouble = if wanted.agent_browser
                || manners.in_agent_browser
                || asks
                || (refused && !is_always)
            {
                if is_always && !wanted.agent_browser {
                    Trouble::OnlyVpn
                } else {
                    let Some(found) = visited(&Visit {
                        agent_browser: Some(AgentVisit {
                            settings: &settings.browser,
                            requested: wanted.agent_browser,
                        }),
                        ..visit
                    }) else {
                        continue 'settings;
                    };
                    match (found, refusal) {
                        (Ok(found), _) if is_question(&found) => Trouble::Check,
                        (Ok(browser), Some((found, way))) if is_refusal(status(&browser)) => {
                            return Ok((
                                found,
                                if can_ask {
                                    Some(MAY_ASK.into())
                                } else {
                                    note(way)
                                },
                            ));
                        }
                        (Err(Trouble::Failure(Failure::Refused(_))), Some((found, way))) => {
                            return Ok((
                                found,
                                if can_ask {
                                    Some(MAY_ASK.into())
                                } else {
                                    note(way)
                                },
                            ));
                        }
                        (Ok(found), _) => {
                            let note = "read in the agent browser, which can get into some sites that the browser for reading cannot";
                            return Ok((found, Some(note.into())));
                        }
                        (
                            Err(Trouble::Failure(
                                Failure::Vpn(reason)
                                | Failure::Silent(reason)
                                | Failure::Other(reason),
                            )),
                            _,
                        ) => Trouble::AgentBrowser(reason),
                        (Err(trouble), _) => return Err(trouble.told(address)),
                    }
                }
            } else if let Some((found, way)) = refusal {
                let note = if can_ask {
                    Some(MAY_ASK.into())
                } else {
                    note(way)
                };
                return Ok((found, note));
            } else if let Some(status) = refused_status {
                Trouble::Failure(Failure::Refused(status))
            } else if let Some(reason) = silence {
                Trouble::Failure(Failure::Silent(reason))
            } else {
                Trouble::NoVpn
            };
            let mut told = trouble.told(address) + &broken.concat();
            if can_ask && !manners.in_agent_browser {
                told += &format!(" {MAY_ASK}.");
            }
            return Err(told);
        }
    }

    /// The page as text.
    pub fn page(
        &self,
        wanted: &Wanted,
        settings: &dyn Fn() -> Settings,
    ) -> Result<Arc<Page>, String> {
        let wanted = &Wanted {
            address: self.address(wanted)?,
            pages: wanted.pages.clamp(1, MOST_PAGES),
            ..*wanted
        };
        let address = &*wanted.address;
        // What follows a `#` is only a place on the page, except in apps that keep their own address there.
        let place = address.split_once('#').map_or("", |(_, place)| place);
        let known = if place.contains('/') {
            address
        } else {
            address.split('#').next().unwrap_or_default()
        };
        let now = settings();
        check_vpn(wanted, &now)?;
        let always = now.vpn.usage == VpnUse::Always;
        let key = format!(
            "{always} {} {} {:?} {known}",
            wanted.pages,
            wanted.through_vpn,
            agent_route(wanted, &now)
        );
        self.texts.kept(&key, wanted.anew, || {
            let load = |visit: &Visit| self.web.load(visit);
            let status = |loaded: &Loaded| loaded.status;
            let (mut loaded, note) = self.visited(wanted, settings, load, is_check, status)?;
            loaded.notes.splice(..0, note);
            let base = loaded.address.clone();
            let mut keys = self.keys.lock().unwrap();
            Ok(page(loaded, &mut keys, &|address| absolute(&base, address)))
        })
    }

    /// The page as pictures.
    pub fn pictures(
        &self,
        wanted: &Wanted,
        settings: &dyn Fn() -> Settings,
    ) -> Result<Arc<Pictures>, String> {
        let wanted = &Wanted {
            address: self.address(wanted)?,
            pages: 1,
            ..*wanted
        };
        let now = settings();
        check_vpn(wanted, &now)?;
        let always = now.vpn.usage == VpnUse::Always;
        let key = format!(
            "{always} {} {:?} {}",
            wanted.through_vpn,
            agent_route(wanted, &now),
            wanted.address
        );
        self.pictures.kept(&key, wanted.anew, || {
            let load = |visit: &Visit| self.web.pictures(visit);
            let is_question = |pictures: &Pictures| is_check_title(&pictures.title);
            let status = |pictures: &Pictures| pictures.status;
            self.visited(wanted, settings, load, is_question, status)
                .map(|(pictures, _)| pictures)
        })
    }
}

fn agent_route<'a>(wanted: &Wanted, settings: &'a Settings) -> (bool, Option<&'a str>) {
    let file = wanted
        .agent_browser
        .then(|| settings.vpn.signed_in_file(&wanted.address))
        .flatten()
        .flatten();
    (wanted.agent_browser, file)
}

fn check_vpn(wanted: &Wanted, settings: &Settings) -> Result<(), String> {
    if wanted.agent_browser {
        return match settings.vpn.signed_in_file(&wanted.address) {
            Some(None) => Err(format!("{CHOOSE_SIGNED_IN_VPN}.")),
            None if settings.vpn.usage == VpnUse::Always => Err(
                "The user set VPN use to Always. Ask them to add this website and choose its VPN on the VPN page in Riggy's settings.".into(),
            ),
            _ => Ok(()),
        };
    }
    if !settings.vpn.files().is_empty() {
        return Ok(());
    }
    if settings.vpn.usage == VpnUse::Always && !is_near(&host(&wanted.address)) {
        return Err(NO_FILES_IN_ALWAYS.into());
    }
    if wanted.through_vpn {
        return Err("The user has named no VPN in Riggy's settings.".into());
    }
    Ok(())
}

/// Why a page could not be read.
enum Trouble {
    /// It asks in the agent browser too.
    Check,
    /// It lets in only the agent browser, where it could not be read for this reason.
    AgentBrowser(String),
    /// It was asked too often.
    TooOften,
    /// It lets in only the agent browser, and the user wants to read only through a VPN.
    OnlyVpn,
    /// Nobody has got as far as the website.
    NoVpn,
    Failure(Failure),
}

impl Trouble {
    /// A sentence for the agent.
    fn told(self, address: &str) -> String {
        const ASKS: &str = "asks for a proof that a human is there";
        match self {
            Self::Check => format!(
                "{address} {ASKS}, in the agent browser too. Show it to the user with `show_page` and the reason `check`, and read it again when they say that it is done."
            ),
            Self::AgentBrowser(reason) => {
                format!("{address} could not be read in the agent browser: {reason}.")
            }
            Self::TooOften | Self::Failure(Failure::TooOften) => format!(
                "{address} could not be read: this website says that it was asked too often. Leave it alone for the next {} minutes, with every other tool, too. Go on without it, and tell the user.",
                BANNED.as_secs() / 60
            ),
            Self::OnlyVpn => format!(
                "{address} could not be read through a VPN. The user wants Riggy to read pages only through a VPN, so it cannot try the agent browser. Tell the user."
            ),
            Self::NoVpn => format!(
                "{address} could not be read, since the user wants Riggy to read pages only through a VPN."
            ),
            Self::Failure(Failure::Refused(status)) => {
                format!("{address} could not be read: HTTP {status}.")
            }
            Self::Failure(
                Failure::Vpn(reason) | Failure::Silent(reason) | Failure::Other(reason),
            ) => format!("{address} could not be read: {reason}."),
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
    fn ways(
        usage: VpnUse,
        agreed: bool,
        addresses: &[&str],
    ) -> (Result<Vec<String>, String>, String) {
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
}
