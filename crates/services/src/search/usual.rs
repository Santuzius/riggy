//! Asking the engines without a warning: all at once, and those that block this computer again through the user's VPNs, if they allow that.

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{AskFailure, Found, Hit, Query, Silent};
use riggy_domain::vpn::Way;

use super::{blocked_for, chosen};

/// With so many pages one VPN is enough, even if an engine blocks that one too.
const ENOUGH: usize = 5;

#[derive(Default)]
pub(super) struct Answers<'a> {
    /// The pages of each answer.
    pub(super) hits: Vec<Vec<Hit>>,
    pub(super) silent: Vec<Silent>,
    /// The VPNs that do not work, and why.
    pub(super) broken: Vec<(&'a str, String)>,
    /// The VPNs that could not be used while other searches were running.
    pub(super) busy: Vec<&'a str>,
    /// Why nothing can be asked without a VPN.
    pub(super) failure: Option<String>,
    /// The engines that the next way may reach.
    left: Vec<&'static str>,
    is_through_vpn: bool,
}

/// Asks these engines in these ways, one after the other. Only pages that are `right` count.
pub(super) fn ask<'a>(
    engines: &dyn SearchEngines,
    keys: Vec<&'static str>,
    ways: &[Way<'a>],
    query: &Query,
    is_right: impl Fn(&Hit) -> bool,
) -> Answers<'a> {
    let mut answers = Answers {
        left: keys,
        ..Answers::default()
    };
    for &way in ways {
        if answers.left.is_empty() || answers.is_through_vpn && answers.count() >= ENOUGH {
            break;
        }
        let answer = engines.ask(query, &answers.left, way);
        answers.take(answer, way, &is_right);
    }
    // The engines with a warning, which are asked meanwhile, can be what keeps the VPNs busy.
    if answers.count() == 0 && !answers.left.is_empty() && !answers.busy.is_empty() {
        let way = Way::Vpn(answers.busy.remove(0));
        let answer = chosen::ask_patiently(engines, &answers.left, way, query);
        answers.take(answer, way, &is_right);
    }
    answers
}

impl<'a> Answers<'a> {
    fn count(&self) -> usize {
        self.hits.iter().map(Vec::len).sum()
    }

    fn take(
        &mut self,
        answer: Result<Found, AskFailure>,
        way: Way<'a>,
        is_right: impl Fn(&Hit) -> bool,
    ) {
        match (answer, way) {
            (Ok(mut found), _) => {
                found.hits.retain(is_right);
                self.hits.push(found.hits);
                self.is_through_vpn |= matches!(way, Way::Vpn(_));
                note(&mut self.silent, &self.left, &found.silent);
                self.left.retain(|&key| {
                    let mut silent = found.silent.iter();
                    silent.any(|engine| engine.engine == key && may_help(way, engine))
                });
            }
            (Err(AskFailure::Busy), Way::Vpn(file)) => self.busy.push(file),
            (Err(AskFailure::Other(reason)), Way::Vpn(file)) => self.broken.push((file, reason)),
            // Then a VPN is no help either.
            (Err(failure), Way::Direct) => {
                self.failure = Some(failure.to_string());
                self.left.clear();
            }
        }
    }
}

/// Whether the next VPN may bring an answer from an engine that has been silent for this reason.
fn may_help(way: Way<'_>, engine: &Silent) -> bool {
    match way {
        Way::Direct => blocked_for(engine).is_some(),
        // The server of the VPN can be the reason as well, but not for a page that SearXNG does not understand.
        Way::Vpn(_) => !engine.reason.to_lowercase().contains("pars"),
    }
}

/// Keeps why each engine was silent the last time, until it answers. That it blocks matters more than any other reason.
fn note(known: &mut Vec<Silent>, asked: &[&str], silent: &[Silent]) {
    known.retain(|engine| {
        let new = silent.iter().find(|new| new.engine == engine.engine);
        let is_kept = |new: &Silent| blocked_for(new).is_none() && blocked_for(engine).is_some();
        new.map_or(!asked.contains(&engine.engine.as_str()), is_kept)
    });
    for engine in silent {
        if !known.iter().any(|known| known.engine == engine.engine) {
            known.push(engine.clone());
        }
    }
}
