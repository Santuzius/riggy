//! The pauses between two visits to one website, for all agents together.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use riggy_domain::reading::Manners;
use url::Url;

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
pub(super) fn website(address: &str) -> String {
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
pub(super) fn host(address: &str) -> String {
    let parsed = Url::parse(address).or_else(|_| Url::parse(&format!("https://{address}")));
    let host = parsed.ok().and_then(|url| Some(url.host_str()?.to_owned()));
    host.unwrap_or_default()
}
