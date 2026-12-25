//! The tabs an agent opens in its browser through Browser MCP. They close without the agent's help as soon as it no longer needs them.

use std::sync::{Condvar, Mutex, RwLock};
use std::time::{Duration, Instant};

use riggy_domain::agent::{AgentState, Said};

/// How long an agent may leave its tabs unused while it works.
const UNUSED: Duration = Duration::from_secs(5 * 60);
/// How long they stay after it has reported that it is done, since the user may go on at once. If a helper uses them after that, the time above counts.
const DONE: Duration = Duration::from_secs(30);
/// How often to look.
const LOOK: Duration = Duration::from_secs(10);

/// When the agent uses its tabs.
#[derive(Default)]
pub struct Tabs {
    /// None while there are none.
    last_use: Mutex<Option<Instant>>,
    /// Shared by the calls that run; closing needs it alone.
    in_use: RwLock<()>,
    /// Held while the tabs close.
    closing: Mutex<()>,
    has_left: Mutex<bool>,
    leaving: Condvar,
}

impl Tabs {
    /// The result of `call`, which uses the tabs.
    pub fn used<T>(&self, call: impl FnOnce() -> T) -> T {
        let _in_use = self.in_use.read().unwrap();
        let now = || *self.last_use.lock().unwrap() = Some(Instant::now());
        now();
        let result = call();
        now();
        result
    }

    /// Runs `close` whenever the tabs are no longer needed, until the agent leaves. `said` is what it has said last.
    pub fn tidy_up(&self, said: impl Fn() -> Option<Said>, close: impl Fn()) {
        while !self.leaves_within(LOOK) {
            let last_use = *self.last_use.lock().unwrap();
            let Some(last_use) = last_use.filter(|time| time.elapsed() >= DONE) else {
                continue;
            };
            if !is_needed(last_use.elapsed(), said()) {
                self.close_unused(last_use, &close);
            }
        }
    }

    /// Runs `close` unless the agent has used its tabs since `last_use`.
    fn close_unused(&self, last_use: Instant, close: impl Fn()) {
        let _closing = self.closing.lock().unwrap();
        // A call that comes now waits, and then starts without tabs.
        let Ok(_alone) = self.in_use.try_write() else {
            return;
        };
        if *self.last_use.lock().unwrap() == Some(last_use) {
            close();
            *self.last_use.lock().unwrap() = None;
        }
    }

    /// The agent is gone: runs `close` if there may be tabs, and returns when they are closed, whoever does it.
    pub fn leave(&self, close: impl Fn()) {
        *self.has_left.lock().unwrap() = true;
        self.leaving.notify_all();
        let _closing = self.closing.lock().unwrap();
        let had_tabs = self.last_use.lock().unwrap().take().is_some();
        if had_tabs {
            close();
        }
    }

    fn leaves_within(&self, time: Duration) -> bool {
        let has_left = self.has_left.lock().unwrap();
        let (has_left, _) = self
            .leaving
            .wait_timeout_while(has_left, time, |has_left| !*has_left)
            .unwrap();
        *has_left
    }
}

/// Whether the agent still needs tabs that it has not used for `idle`. What it said before it used them says nothing about them.
fn is_needed(idle: Duration, said: Option<Said>) -> bool {
    let said = said.filter(|said| said.ago < idle);
    match said.map(|said| (said.state, said.ago)) {
        Some((AgentState::Done, ago)) => ago < DONE,
        // The user may think for as long as they like, for example about a form that the agent has filled in.
        Some((AgentState::Question | AgentState::Plan, _)) => true,
        Some((AgentState::Working, _)) | None => idle < UNUSED,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OwnTab {
    /// What Browser MCP calls it.
    pub number: String,
    pub title: String,
    pub url: String,
}

/// The tabs that Browser MCP marks as the agent's in its answer to `tab list`, with lines like `* 12 "Title" — https://example.org (yours, active)`.
pub fn own_tabs(list: &str) -> Vec<OwnTab> {
    list.lines().filter_map(own_tab).collect()
}

/// None if the line is about something else.
fn own_tab(line: &str) -> Option<OwnTab> {
    let line = line
        .strip_suffix(" (yours)")
        .or_else(|| line.strip_suffix(" (yours, active)"))?;
    let (number, rest) = line.trim_start_matches(['*', ' ']).split_once(' ')?;
    if !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // The title is the page's own and may contain anything, an address no spaces.
    let (title, url) = rest.rsplit_once(" — ")?;
    let title = title
        .split_once('"')
        .map_or("", |(_, title)| title.strip_suffix('"').unwrap_or(title));
    Some(OwnTab {
        number: number.into(),
        title: title.into(),
        url: url.into(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn what_the_agent_said_after_its_last_use_decides() {
        let seconds = Duration::from_secs;
        let said = |state, ago| {
            Some(Said {
                state,
                ago: seconds(ago),
            })
        };
        for (idle, said, needed) in [
            (299, None, true),
            (300, None, false),
            (300, said(AgentState::Working, 10), false),
            (200, said(AgentState::Done, 29), true),
            (31, said(AgentState::Done, 30), false),
            // Before a new task, for which it has used the tabs already.
            (30, said(AgentState::Done, 60), true),
            (9000, said(AgentState::Question, 8999), true),
            (9000, said(AgentState::Plan, 8999), true),
            (300, said(AgentState::Question, 400), false),
        ] {
            assert_eq!(is_needed(seconds(idle), said), needed, "{idle} {said:?}");
        }
    }

    #[test]
    fn tabs_close_once_and_not_while_they_are_used() {
        let closed = AtomicUsize::new(0);
        let close = || {
            closed.fetch_add(1, Ordering::Relaxed);
        };
        let tabs = Tabs::default();
        let last_use = |tabs: &Tabs| tabs.last_use.lock().unwrap().unwrap();
        tabs.used(|| tabs.close_unused(last_use(&tabs), close));
        let earlier = last_use(&tabs);
        tabs.used(|| ());
        tabs.close_unused(earlier, close);
        assert_eq!(closed.load(Ordering::Relaxed), 0);
        tabs.close_unused(last_use(&tabs), close);
        assert_eq!(closed.load(Ordering::Relaxed), 1);
        // There are none any more.
        tabs.leave(close);
        assert_eq!(closed.load(Ordering::Relaxed), 1);
        tabs.used(|| ());
        tabs.leave(close);
        tabs.leave(close);
        assert_eq!(closed.load(Ordering::Relaxed), 2);
        tabs.tidy_up(|| None, close);
    }

    #[test]
    fn only_the_agents_own_tabs_are_named() {
        let list = "  3 \"Bank (yours)\" — https://example.org/a (active)\n* 12 \"A \"B\" — C\" — https://example.org (yours)\n  100001 [Vivaldi] \"\" — about:blank (yours, active)\nSeveral browsers are connected (yours)";
        let tab = |number: &str, title: &str, url: &str| OwnTab {
            number: number.into(),
            title: title.into(),
            url: url.into(),
        };
        assert_eq!(
            own_tabs(list),
            [
                tab("12", "A \"B\" — C", "https://example.org"),
                tab("100001", "", "about:blank"),
            ]
        );
        assert!(own_tabs("(no tabs)").is_empty());
    }
}
