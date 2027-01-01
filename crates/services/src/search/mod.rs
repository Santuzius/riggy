//! Searching the web with several search engines at once.

mod chosen;
mod scientific;

use std::collections::HashSet;

use riggy_domain::ports::SearchEngines;
use riggy_domain::search::{
    AskFailure, Fault, Found, Hit, Query, SearchSettings, Silent, known_name,
};
use riggy_domain::vpn::{NO_FILES_IN_ALWAYS, VpnSettings, VpnUse, Way, vpn_name};

/// With fewer results the other engines are asked too.
const FEW: usize = 5;
/// As many results as an answer has at most.
const MOST: usize = 20;
/// How long engines stay blocked, in minutes, by words in their reason. SearXNG asks them again after that.
const BLOCKED: [(&str, u32); 4] = [
    ("captcha", 10),
    ("too many requests", 3),
    ("access denied", 3),
    ("suspended", 3),
];

/// Asks the engines that these settings allow, in the ways that the user allows, until enough is found. An error is made of sentences for whoever has asked.
pub fn search(
    engines: &dyn SearchEngines,
    settings: &SearchSettings,
    vpn: &VpnSettings,
    query: &Query,
) -> Result<Found, Fault> {
    let (words, website) = without_operator(query);
    if words.is_empty() {
        return Err(Fault::Asked(
            "There is nothing to search for: `words` is empty.".into(),
        ));
    }
    let (first, others) = settings.keys();
    let warned = settings.warned();
    // Without these only engines are left that have a way of their own.
    let has_usual = !first.is_empty();
    let is_off = match query.scientific {
        true => settings.sources().is_empty(),
        false => !has_usual && warned.is_empty(),
    };
    if is_off {
        return Err(Fault::Asked(
            "All search engines are switched off in Riggy's settings.".into(),
        ));
    }
    let files = vpn.files();
    let is_always = vpn.usage == VpnUse::Always;
    if is_always && files.is_empty() {
        return Err(Fault::Asked(NO_FILES_IN_ALWAYS.into()));
    }
    if query.through_vpn && files.is_empty() {
        return Err(Fault::Asked(
            "The user has named no VPN in Riggy's settings.".into(),
        ));
    }
    let ways = vpn.ways(query.through_vpn);
    let asked = Query {
        language: query.language.as_deref().map(language).transpose()?,
        words: match &website {
            Some(website) => format!("{words} site:{website}"),
            None => words,
        },
        website: None,
        ..query.clone()
    };
    if query.scientific {
        if website.is_some() || query.period.is_some() {
            return Err(Fault::Asked(
                "A scientific search goes with neither `website` nor `period`.".into(),
            ));
        }
        return scientific::search(engines, settings, vpn, &ways, &asked);
    }
    let host = website.as_deref().map(host);
    let mut found = Found::default();
    // The VPNs that do not work, and why.
    let mut broken: Vec<(&str, String)> = Vec::new();
    let mut busy = HashSet::new();
    for keys in [first, others] {
        let mut left = keys;
        for &way in &ways {
            if left.is_empty() || found.hits.len() >= FEW {
                break;
            }
            if let Way::Vpn(file) = way
                && (busy.contains(file) || broken.iter().any(|(known, _)| *known == file))
            {
                continue;
            }
            match (engines.ask(&asked, &left, way), way) {
                (Ok(mut more), _) => {
                    let silent = std::mem::take(&mut more.silent);
                    add(&mut found, more.hits, host.as_deref());
                    note(&mut found.silent, &left, &silent);
                    left.retain(|&key| {
                        let mut silent = silent.iter();
                        silent.any(|engine| engine.engine == key && may_help(way, engine))
                    });
                }
                (Err(AskFailure::Busy), Way::Vpn(file)) => {
                    busy.insert(file);
                }
                (Err(AskFailure::Other(reason)), Way::Vpn(file)) => broken.push((file, reason)),
                // The second try must not cost the results of the first one.
                (Err(_), Way::Direct) if !found.hits.is_empty() => break,
                (Err(reason), Way::Direct) => {
                    return Err(Fault::Unanswered(format!(
                        "The search does not work: {reason}."
                    )));
                }
            }
        }
    }
    if found.hits.len() < FEW {
        for answer in chosen::ask_all(engines, &warned, settings, vpn, &asked) {
            add(&mut found, answer.hits, host.as_deref());
            found.silent.extend(answer.silent);
        }
    }
    found.hits.truncate(MOST);
    if !found.hits.is_empty() {
        return Ok(found);
    }
    let no_way = broken.len() + busy.len() == ways.len();
    let Some(mut reason) = trouble(&found.silent, is_always || !has_usual, no_way) else {
        return Ok(found);
    };
    for (file, fault) in &broken {
        reason += &format!(
            " The user's VPN \"{}\" does not work: {fault}.",
            vpn_name(file)
        );
    }
    if !busy.is_empty() {
        reason += " Some VPN routes were unavailable while other searches were running.";
    }
    let has_asked = broken.len() + busy.len() < files.len();
    if is_always {
        reason += " The user wants Riggy to search only through a VPN.";
    } else if has_usual && ways.len() > 1 && has_asked {
        reason += " They do not answer through the user's VPN either.";
    }
    if let Some(minutes) = wait(&found.silent) {
        reason += &format!(" The same search may work again in about {minutes} minutes.");
    }
    let can_ask = has_usual && vpn.usage == VpnUse::Ask && !query.through_vpn && !files.is_empty();
    Err(match can_ask {
        true => Fault::NeedsVpn(reason),
        false => Fault::Unanswered(reason),
    })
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

/// The words without a website that is written among them, and the website.
fn without_operator(query: &Query) -> (String, Option<String>) {
    let (sites, words): (Vec<_>, Vec<_>) = query
        .words
        .split_whitespace()
        .partition(|word| without_start(word, "site:").is_some_and(|site| !site.is_empty()));
    let written = sites.first().and_then(|site| without_start(site, "site:"));
    let written = written.map(Into::into);
    let website = query.website.clone().or(written);
    let website = website.map(|website| {
        let bare = website.trim().trim_end_matches('/');
        let bare = bare.split_once("://").map_or(bare, |(_, rest)| rest);
        // Also "*.github.com" and ".de".
        let bare = bare.trim_start_matches(['*', '.']);
        without_start(bare, "www.").unwrap_or(bare).to_owned()
    });
    (
        words.join(" "),
        website.filter(|website| !website.is_empty()),
    )
}

/// `text` without `start`, which may be written in capitals.
fn without_start<'a>(text: &'a str, start: &str) -> Option<&'a str> {
    let (begin, rest) = text.split_at_checked(start.len())?;
    begin.eq_ignore_ascii_case(start).then_some(rest)
}

/// The code of a language as SearXNG takes it: "de" or "de-AT".
fn language(code: &str) -> Result<String, String> {
    let (language, country) = match code.split_once(['-', '_']) {
        Some((language, country)) => (language, Some(country)),
        None => (code, None),
    };
    let is_code = |part: &str, lengths: &[usize]| {
        lengths.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
    };
    if !is_code(language, &[2, 3]) || !country.is_none_or(|country| is_code(country, &[2])) {
        return Err(format!(
            "{code:?} is no code of a language. Write it like `de` or `de-AT`."
        ));
    }
    let language = language.to_ascii_lowercase();
    Ok(match country {
        Some(country) => format!("{language}-{}", country.to_ascii_uppercase()),
        None => language,
    })
}

/// The name of the computer in an address, with or without `https://`, as computers write it: "xn--mller-kva.de" for "Müller.de".
fn host(address: &str) -> String {
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or_default();
    idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_ascii_lowercase())
}

/// Adds what is new, and only from this website if there is one: not every engine keeps to it.
fn add(found: &mut Found, more: Vec<Hit>, website: Option<&str>) {
    let is_right = |hit: &Hit| {
        website.is_none_or(|website| {
            let host = host(&hit.url);
            host.strip_suffix(website)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    };
    let mut known: HashSet<String> = found.hits.iter().map(|hit| hit.url.clone()).collect();
    let hits = more.into_iter().filter(is_right);
    found
        .hits
        .extend(hits.filter(|hit| known.insert(hit.url.clone())));
}

/// How many minutes this engine stays blocked, if it is that.
fn blocked_for(engine: &Silent) -> Option<u32> {
    let reason = engine.reason.to_lowercase();
    let known = BLOCKED.iter().find(|(word, _)| reason.contains(word));
    known.map(|(_, minutes)| *minutes)
}

/// When to ask the first of the blocked engines again, in minutes.
fn wait(silent: &[Silent]) -> Option<u32> {
    silent.iter().filter_map(blocked_for).min()
}

/// Which engines do not answer, and why, if that is the reason for finding nothing. Where there is only one kind of way, every reason counts, and also that no VPN works.
fn trouble(silent: &[Silent], every_counts: bool, has_no_way: bool) -> Option<String> {
    if has_no_way {
        return Some("The search does not work.".into());
    }
    let counts = |engine: &&Silent| every_counts || blocked_for(engine).is_some();
    // Some are asked in two ways.
    let mut known = HashSet::new();
    let names = silent.iter().filter(counts).filter_map(|engine| {
        let name = known_name(&engine.engine);
        let is_new = known.insert(name);
        is_new.then(|| format!("{name} ({})", engine.reason))
    });
    let names: Vec<_> = names.collect();
    (!names.is_empty()).then(|| {
        let names = names.join(", ");
        format!("No results, and these search engines do not answer at the moment: {names}.")
    })
}

#[cfg(test)]
mod tests;
