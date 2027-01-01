//! Which way leads to a website: directly, through a VPN or in the agent browser, and which of them are blocked.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use riggy_domain::settings::Settings;
use riggy_domain::vpn::{CHOOSE_SIGNED_IN_VPN, NO_FILES_IN_ALWAYS, VpnUse, Way, is_near, vpn_name};

use super::trouble::Trouble;
use super::turns::{host, website};
use super::{BANNED, Reader, Wanted};

/// How long a way is left out on which a website has asked for a human, or to which it did not answer.
const REMEMBERED: Duration = Duration::from_secs(60 * 60);

/// The file of its VPN; empty if it has none.
pub(super) fn file(way: Way<'_>) -> String {
    match way {
        Way::Direct => String::new(),
        Way::Vpn(file) => file.into(),
    }
}

/// What an agent has to know about a page that was reached in this way.
pub(super) fn note(way: Way<'_>) -> Option<String> {
    let Way::Vpn(file) = way else {
        return None;
    };
    let name = vpn_name(file);
    Some(format!(
        "read through the user's VPN \"{name}\", so prices and the language may be those of another country"
    ))
}

pub(super) struct Block {
    since: Instant,
    /// A proof-of-human check or a last refusal. Try other ways until this is forgotten.
    skip: bool,
}

impl Reader {
    pub(super) fn is_banned(&self, website: &str) -> bool {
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
    pub(super) fn is_blocked(&self, website: &str, way: Way<'_>) -> Option<bool> {
        let blocked = self.blocked.lock().unwrap();
        let block = blocked.get(&(website.to_owned(), file(way)));
        let block = block.filter(|block| block.since.elapsed() < REMEMBERED);
        block.map(|block| block.skip)
    }

    pub(super) fn block<'a>(
        &self,
        website: &str,
        skip: bool,
        ways: impl IntoIterator<Item = Way<'a>>,
    ) {
        let mut blocked = self.blocked.lock().unwrap();
        blocked.retain(|_, block| block.since.elapsed() < REMEMBERED);
        for way in ways {
            let since = Instant::now();
            blocked.insert((website.to_owned(), file(way)), Block { since, skip });
        }
    }
}

pub(super) fn agent_route<'a>(wanted: &Wanted, settings: &'a Settings) -> (bool, Option<&'a str>) {
    let file = wanted
        .agent_browser
        .then(|| settings.vpn.signed_in_file(&wanted.address))
        .flatten()
        .flatten();
    (wanted.agent_browser, file)
}

pub(super) fn check_vpn(wanted: &Wanted, settings: &Settings) -> Result<(), String> {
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
