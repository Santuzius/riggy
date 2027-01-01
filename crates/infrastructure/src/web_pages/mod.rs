//! Web pages as an invisible browser shows them. It starts with the first page and ends when none has been read for a while.

mod browser;
pub(crate) mod devtools;
mod files;
mod hands;
mod keys;
mod loading;
mod outlining;
mod plugins;
mod sheet;
mod tab;

use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::ports::WebPages;
use riggy_domain::reading::{
    Content, Failure, Loaded, Manners, Origin, Pictures, TOO_MANY, Visit, is_refusal,
};
use riggy_domain::settings::BrowserSettings;
use riggy_domain::vpn::Way;
use url::Url;

pub use self::browser::pack as browser_pack;
use self::browser::{Browser, program};
use self::devtools::DevTools;
use self::files::Visitor;
pub use self::hands::HandsInBrowser;
use self::loading::Reading;
use self::plugins::Plugins;
pub use self::plugins::pack;
use self::tab::{Frame, Tab};
use crate::packs::Pack;
use crate::vpn::{VpnInUse, Vpns};
use crate::window_manager::Backstage;

/// How many pages are open at once.
const AT_ONCE: usize = 4;
/// It ends when nothing has been read for this long.
const IDLE: Duration = Duration::from_secs(5 * 60);
/// How long one page may take altogether.
const PATIENCE: Duration = Duration::from_secs(45);

/// Chromium's names for connections that may work the next time.
const DROPPED: [&str; 4] = [
    "ERR_CONNECTION_RESET",
    "ERR_CONNECTION_CLOSED",
    "ERR_EMPTY_RESPONSE",
    "ERR_NETWORK_CHANGED",
];

/// Parts of its names for websites that do not answer, or that end what they have begun.
const SILENCE: [&str; 5] = [
    "ERR_CONNECTION_",
    "ERR_TIMED_OUT",
    "ERR_EMPTY_RESPONSE",
    "ERR_HTTP2_PROTOCOL_ERROR",
    "does not answer",
];

/// Chromium matches the host written in the URL, before looking up its address.
const NEAR_BYPASS: &str = concat!(
    "<local>;localhost;*.localhost;local;*.local;lan;*.lan;internal;*.internal;home;*.home;",
    "*.localhost.;*.local.;*.lan.;*.internal.;*.home.;",
    "127.0.0.0/8;10.0.0.0/8;172.16.0.0/12;192.168.0.0/16;169.254.0.0/16;",
    "[::1];fc00::/7;fe80::/10"
);

/// A proxy that refuses everything at once: only the system itself could listen there, and nothing does.
const NOWHERE: &str = "socks5://127.0.0.1:1";

const PDF: &str = "application/pdf";

/// For an agent, which passes it on to the user.
const MISSING: &str = "there is no browser for reading on this computer. The user can download one in the settings of Riggy, under \"MCP servers\" on the tab \"Browser\"";

/// Starts the agent browser of these settings unless it runs, and returns the address of its DevTools.
pub type AgentBrowser =
    Box<dyn Fn(&BrowserSettings, Option<(&str, bool)>) -> Result<String, String> + Send + Sync>;

/// The folders that have plugins at the moment. The plugin in a later one takes the place of one with the same name.
type PluginFolders = Box<dyn Fn() -> Vec<PathBuf> + Send + Sync>;

pub struct PageReader {
    agent_browser: AgentBrowser,
    /// The browser that Riggy fetches where the system has none.
    fetched: Arc<Pack>,
    /// For the browser's profile.
    folder: PathBuf,
    plugins: PluginFolders,
    vpns: Arc<Vpns>,
    /// Where the agent browser's window is drawn.
    backstage: Backstage,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    /// A page has been closed.
    closed: Condvar,
}

#[derive(Default)]
struct State {
    browser: Option<Arc<Browser>>,
    open: usize,
    last_used: Option<Instant>,
    /// Each browser gets a folder of its own, since the one before may still be busy deleting its.
    started: u32,
}

impl PageReader {
    /// `folder` is for the browser's profile.
    pub fn new(
        folder: PathBuf,
        fetched: Arc<Pack>,
        plugins: PluginFolders,
        vpns: Arc<Vpns>,
        agent_browser: AgentBrowser,
        backstage: Backstage,
    ) -> Self {
        Self {
            agent_browser,
            fetched,
            folder,
            plugins,
            vpns,
            backstage,
            shared: Arc::default(),
        }
    }

    /// The program that reads pages, if there is one.
    fn program(&self) -> Option<PathBuf> {
        program().or_else(|| Some(browser::fetched(&self.fetched.present()?)))
    }

    /// The browser, for one page. Waits until there is room for it.
    fn used(&self) -> Result<(Arc<Browser>, Use<'_>), String> {
        let mut state = self.shared.state.lock().unwrap();
        while state.open >= AT_ONCE {
            state = self.shared.closed.wait(state).unwrap();
        }
        // It may have crashed.
        let running = state.browser.clone();
        let running = running.filter(|browser| !browser.devtools.is_closed());
        let browser = match running {
            Some(browser) => browser,
            None => {
                state.started += 1;
                let folder = self.folder.join(state.started.to_string());
                self.fetched.tidy();
                let program = self.program().ok_or(MISSING)?;
                let browser = Arc::new(Browser::started(&program, &folder)?);
                state.browser = Some(browser.clone());
                self.end_when_idle(&browser);
                browser
            }
        };
        state.open += 1;
        Ok((browser, Use(&self.shared)))
    }

    fn end_when_idle(&self, browser: &Arc<Browser>) {
        let (shared, browser) = (self.shared.clone(), Arc::downgrade(browser));
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(IDLE / 10);
                let mut state = shared.state.lock().unwrap();
                let Some(browser) = browser.upgrade() else {
                    return;
                };
                let is_idle =
                    state.open == 0 && state.last_used.is_none_or(|used| used.elapsed() >= IDLE);
                let is_present =
                    (state.browser.as_ref()).is_some_and(|present| Arc::ptr_eq(present, &browser));
                if !is_present || is_idle {
                    if is_present {
                        state.browser = None;
                    }
                    return;
                }
            }
        });
    }

    /// What `work` does with the browser, which gets a second try if the browser has crashed meanwhile, maybe because of another page.
    fn with_browser<T>(&self, work: impl Fn(&Browser) -> Result<T, Failure>) -> Result<T, Failure> {
        {
            let (browser, _use) = self.used()?;
            let result = work(&browser);
            if result.is_ok() || !browser.devtools.is_closed() {
                return result;
            }
        }
        let (browser, _use) = self.used()?;
        work(&browser)
    }

    /// What `work` finds in a tab where the page begins to load. Outside of the agent browser it also gets to know as whom to fetch more.
    fn in_tab<T>(
        &self,
        visit: &Visit,
        work: impl Fn(Tab, Option<&Visitor>) -> Result<T, String>,
    ) -> Result<T, Failure> {
        let address = Plugins::present(&(self.plugins)()).completed(visit.address);
        if let Some(browser) = visit.agent_browser {
            let socket =
                (self.agent_browser)(browser.settings, Some((&address, browser.requested)))?;
            let devtools = Arc::new(DevTools::over_socket(&socket)?);
            let _drawn = self.backstage.entered();
            let _front = self.backstage.front().lock().unwrap();
            let tab = Tab::in_agent_browser(&devtools, &address, visit.is_check)?;
            is_page(&tab)?;
            return work(tab, None).map_err(Failure::Other);
        }
        // It stays at least until the page has been read.
        let (vpn, mut proxy) = match visit.way {
            Way::Direct => visit
                .local_vpns
                .and_then(|files| {
                    files.iter().find_map(|file| {
                        let vpn = self.vpns.used(file).ok()?;
                        let proxy = vpn.open_address().ok()?;
                        Some((vpn, proxy))
                    })
                })
                .map_or((None, None), |(vpn, proxy)| (Some(vpn), Some(proxy))),
            Way::Vpn(file) => {
                let vpn = self.vpns.used(file).map_err(Failure::Vpn)?;
                let proxy = vpn.open_address().map_err(Failure::Vpn)?;
                (Some(vpn), Some(proxy))
            }
        };
        let bypass = visit.local_vpns.map(|_| near_bypass(&address));
        if bypass.is_some() && proxy.is_none() {
            proxy = Some(NOWHERE.into());
        }
        self.with_browser(|browser| {
            let mut tab =
                Tab::opened(browser, visit.language, proxy.as_deref(), bypass.as_deref())?;
            go_to(&mut tab, &address)?;
            let visitor = Visitor {
                name: browser.name.clone(),
                vpn: vpn.as_ref().map(VpnInUse::address),
                local_policy: bypass.is_some(),
            };
            work(tab, Some(&visitor)).map_err(Failure::Other)
        })
    }

    fn read(
        &self,
        mut tab: Tab,
        visitor: Option<&Visitor>,
        visit: &Visit,
    ) -> Result<Loaded, String> {
        let &Visit { address, pages, .. } = visit;
        let plugins = Plugins::present(&(self.plugins)());
        let until = Instant::now() + PATIENCE;
        let response = tab.response().clone();
        if response.kind == PDF {
            return files::pdf(address, &visitor.cloned().unwrap_or_default());
        }
        // In the agent browser the user may be signed in, which a request without it would not show.
        // Nor is a website with a plugin asked twice.
        let visitor = visitor.filter(|_| pages <= 1 && !plugins.is_known(address));
        let own_version = visitor.map(|visitor| {
            let (address, visitor) = (address.to_owned(), visitor.clone());
            std::thread::spawn(move || files::own_version(&address, &visitor))
        });
        let mut reading = Reading {
            tab: &mut tab,
            until,
            plugins: &plugins,
            notes: plugins.faults.clone(),
        };
        reading.settle();
        let page = reading.tab.page();
        let html = reading.html(&page);
        let (now, title) = about(&mut reading, &page)?;
        let fitting = plugins
            .fitting(&now, &html)
            .filter(|_| !(visit.is_check)(&title));
        if let Some(fitting) = fitting {
            reading.prepare(&page, fitting);
            let section = reading.section_of_plugin(&page, fitting, Origin::Page, &now, pages);
            if let Some(section) = section {
                return Ok(Loaded {
                    address: now,
                    title,
                    status: response.status,
                    content: Content::Sections {
                        sections: vec![section],
                        own_version: None,
                    },
                    notes: reading.notes,
                });
            }
        }
        reading.notes.extend(plugins.hints(&now, &html));
        reading.load_more(&page);
        reading.scroll(&page);
        let frames = reading.frames();
        let (now, title) = about(&mut reading, &page)?;
        let named = "() => (document.querySelector('link[rel~=alternate][type=\"text/markdown\"]') || {}).href || null";
        let named = reading.tab.script(&page, named, &[])?;
        let mut sections = vec![reading.section(&page, Origin::Page)?];
        for frame in &frames {
            match reading.frame(frame) {
                Ok(section) => sections.push(section),
                Err(reason) => reading.notes.push(format!(
                    "the frame {} could not be read: {reason}",
                    frame.address
                )),
            }
        }
        for number in 2..=pages {
            if !reading.turn_to(number) {
                let note = format!("the list has no page {number}, or no way to it was found");
                reading.notes.push(note);
                break;
            }
            let further = reading.section(&page, Origin::Further(number))?;
            if sections
                .iter()
                .any(|section| section.found == further.found)
            {
                let note = format!("page {number} is the same as the one before");
                reading.notes.push(note);
                break;
            }
            sections.push(further);
        }
        let own_version = own_version
            .and_then(|own| own.join().ok().flatten())
            .or_else(|| {
                let (named, visitor) = named.as_str().zip(visitor)?;
                files::same_origin(named, &now).then(|| files::own_version(named, visitor))?
            });
        Ok(Loaded {
            address: now,
            title,
            status: response.status,
            content: Content::Sections {
                sections,
                own_version,
            },
            notes: reading.notes,
        })
    }
}

fn near_bypass(address: &str) -> String {
    let host = Url::parse(address)
        .ok()
        .and_then(|url| Some(url.host_str()?.to_owned()));
    match host.filter(|host| {
        host.strip_suffix('.').is_some_and(|name| {
            !name.is_empty()
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
    }) {
        Some(host) => format!("{NEAR_BYPASS};{host}"),
        None => NEAR_BYPASS.into(),
    }
}

/// Where the browser is now, and the title of the page.
fn about(reading: &mut Reading, page: &Frame) -> Result<(String, String), String> {
    let about = "() => [location.href, document.title]";
    let about = reading.tab.script(page, about, &[])?;
    let text = |at: usize| about[at].as_str().unwrap_or_default().to_owned();
    Ok((text(0), text(1)))
}

/// Whether a browser shows files of this kind as a page.
fn is_shown(kind: &str) -> bool {
    kind.starts_with("text/")
        || kind.starts_with("image/")
        || ["html", "xml", "json", "javascript"]
            .iter()
            .any(|part| kind.contains(part))
}

/// Lets the page begin to load.
fn go_to(tab: &mut Tab, address: &str) -> Result<(), Failure> {
    if let Err(reason) = tab.go(address, PATIENCE) {
        if let Some(failure) = failure_status(tab.response().status) {
            return Err(failure);
        }
        // Some websites drop a connection now and then.
        if !DROPPED.contains(&reason.as_str()) {
            return Err(failure(reason));
        }
        tab.wait(Duration::from_secs(1));
        tab.go(address, PATIENCE).map_err(|reason| {
            failure_status(tab.response().status).unwrap_or_else(|| failure(reason))
        })?;
    }
    is_page(tab)
}

/// What it means that a page does not open for this reason.
fn failure(reason: String) -> Failure {
    if reason.contains("ERR_PROXY_") {
        Failure::Vpn("it has stopped".into())
    } else if reason.contains("ERR_SOCKS_") {
        // The VPN has been tried out before, so this is the fault of the website or of its name.
        Failure::Silent("the website cannot be reached through the VPN".into())
    } else if SILENCE.iter().any(|part| reason.contains(part)) {
        Failure::Silent(reason)
    } else {
        Failure::Other(reason)
    }
}

fn failure_status(status: u16) -> Option<Failure> {
    match status {
        TOO_MANY => Some(Failure::TooOften),
        status if is_refusal(status) => Some(Failure::Refused(status)),
        _ => None,
    }
}

/// An error if it is something else.
fn is_page(tab: &Tab) -> Result<(), Failure> {
    let response = tab.response();
    if response.status == TOO_MANY {
        return Err(Failure::TooOften);
    }
    let kind = &response.kind;
    if kind.is_empty() || kind == PDF || is_shown(kind) {
        Ok(())
    } else {
        Err(failure_status(response.status)
            .unwrap_or_else(|| Failure::Other(format!("it is a file ({kind}) and no page"))))
    }
}

impl WebPages for PageReader {
    fn manners(&self, address: &str) -> Manners {
        Plugins::present(&(self.plugins)()).manners(address)
    }

    fn load(&self, visit: &Visit) -> Result<Loaded, Failure> {
        self.in_tab(visit, |tab, visitor| self.read(tab, visitor, visit))
    }

    fn pictures(&self, visit: &Visit) -> Result<Pictures, Failure> {
        self.in_tab(visit, |mut tab, _| {
            if tab.response().kind == PDF {
                return Err("a PDF file can only be read as text".into());
            }
            let status = tab.response().status;
            let plugins = Plugins::present(&(self.plugins)());
            let mut reading = Reading {
                tab: &mut tab,
                until: Instant::now() + PATIENCE,
                plugins: &plugins,
                notes: Vec::new(),
            };
            reading.settle();
            let page = reading.tab.page();
            let html = reading.html(&page);
            let (address, title) = about(&mut reading, &page)?;
            if let Some(fitting) = plugins.fitting(&address, &html) {
                reading.prepare(&page, fitting);
            }
            reading.load_more(&page);
            reading.scroll(&page);
            let (parts, all) = reading.pictures()?;
            Ok(Pictures {
                address,
                title,
                status,
                parts,
                all,
            })
        })
    }
}

/// A page that is open.
struct Use<'a>(&'a Shared);

impl Drop for Use<'_> {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.open -= 1;
        state.last_used = Some(Instant::now());
        self.0.closed.notify_one();
    }
}

#[cfg(test)]
mod website {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    /// Starts a small website of these pages, each with its path and its kind, and returns its address.
    pub fn website(pages: &'static [(&str, &str, &str)]) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(&stream).lines();
                    let first = lines.next()?.ok()?;
                    while !lines.next()?.ok()?.is_empty() {}
                    let path = first.split(' ').nth(1)?;
                    let (status, kind, body) = match pages.iter().find(|page| page.0 == path) {
                        Some((_, kind, body)) => ("200 OK", *kind, *body),
                        None => ("404 Not Found", "text/html", "<p>Nothing here</p>"),
                    };
                    let size = body.len();
                    write!(&stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}").ok()
                });
            }
        });
        address
    }
}

#[cfg(test)]
mod tests;
