//! Asking the engines with a warning: each only in the one way that the user has chosen for it. Trying another one after a block would be getting around it.

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{AskFailure, Engine, Found, Hit, Query, SearchSettings, Silent};
use riggy_domain::vpn::{VpnSettings, Way, vpn_name};

/// How often an engine is asked whose VPN cannot be used yet because other searches are running. Each time waits a moment by itself.
const TRIES: usize = 8;

/// What one engine has answered, or why it has not.
#[derive(Default)]
pub(super) struct Answer {
    pub(super) hits: Vec<Hit>,
    pub(super) silent: Option<Silent>,
}

impl Answer {
    pub(super) fn silent(key: &str, reason: String) -> Self {
        Self {
            hits: Vec::new(),
            silent: Some(Silent {
                engine: key.into(),
                reason,
            }),
        }
    }
}

/// Asks all of these at the same time and returns their answers in the same order.
pub(super) fn ask_all(
    engines: &dyn SearchEngines,
    chosen: &[&Engine],
    settings: &SearchSettings,
    vpn: &VpnSettings,
    query: &Query,
) -> Vec<Answer> {
    std::thread::scope(|scope| {
        let asked = chosen
            .iter()
            .map(|engine| scope.spawn(|| ask(engines, engine, settings, vpn, query)));
        // All are started before the first is waited for.
        let asked: Vec<_> = asked.collect();
        let answers = asked.into_iter().map(|answer| answer.join());
        answers.map(Result::unwrap_or_default).collect()
    })
}

pub(super) fn ask(
    engines: &dyn SearchEngines,
    engine: &Engine,
    settings: &SearchSettings,
    vpn: &VpnSettings,
    query: &Query,
) -> Answer {
    let key = engine.keys[0];
    let Some(way) = settings.way(engine.name, vpn) else {
        let reason = "the VPN chosen for it is no longer in Riggy's settings";
        return Answer::silent(key, reason.into());
    };
    match ask_patiently(engines, engine.keys, way, query) {
        Ok(mut found) => Answer {
            silent: found.silent.pop(),
            hits: found.hits,
        },
        Err(failure) => Answer::silent(key, told(failure, way)),
    }
}

/// Asks again while the VPN cannot be used yet.
pub(super) fn ask_patiently(
    engines: &dyn SearchEngines,
    keys: &[&str],
    way: Way<'_>,
    query: &Query,
) -> Result<Found, AskFailure> {
    let mut answer = engines.ask(query, keys, way);
    for _ in 1..TRIES {
        if answer != Err(AskFailure::Busy) {
            break;
        }
        answer = engines.ask(query, keys, way);
    }
    answer
}

/// Why the search could not be sent this way.
pub(super) fn told(failure: AskFailure, way: Way<'_>) -> String {
    match (failure, way) {
        (AskFailure::Busy, _) => "the VPN is busy with other searches".into(),
        (failure, Way::Vpn(file)) => {
            format!("the VPN \"{}\" does not work: {failure}", vpn_name(file))
        }
        (failure, Way::Direct) => failure.to_string(),
    }
}
