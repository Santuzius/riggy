//! Reading pages for all agents: each is loaded once and kept for a while, and no website gets several pages at once.

mod parts;
mod shelf;
#[cfg(test)]
mod tests;
mod trouble;
mod turns;
mod ways;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use riggy_domain::ports::WebPages;
use riggy_domain::reading::{AgentVisit, Failure, Loaded, Pictures, TOO_MANY, Visit, is_refusal};
use riggy_domain::settings::Settings;
use riggy_domain::vpn::{VpnUse, Way, is_near, vpn_name};

use super::links::LinkKeys;
use super::page::{Page, is_check, is_check_title, page};
use shelf::Shelf;
use trouble::Trouble;
use turns::{host, website};
use ways::{Block, agent_route, check_vpn, note};

pub use parts::Part;
pub use turns::Turns;

/// How many pages of a list are read at once.
pub const MOST_PAGES: u32 = 20;
/// How long nobody asks a website again that has said that it was too often.
const BANNED: Duration = Duration::from_secs(10 * 60);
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
