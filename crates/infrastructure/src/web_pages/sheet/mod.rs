//! One tab in which an agent works: finds what it names, and clicks and types there.

mod filling;
mod finding;
mod looking;
mod pointing;

use std::collections::HashMap;
use std::time::Duration;

use serde_json::json;

use super::tab::{Element, Frame, Tab, text};
use looking::Shot;

const REACH: &str = include_str!("../scripts/using/reach.js");
/// How long something may take to appear and to become usable.
const APPEAR: Duration = Duration::from_secs(5);
const LOOK: Duration = Duration::from_millis(100);
/// How long a page gets to react before it is looked at whether it loads something.
const REACT: Duration = Duration::from_millis(150);
/// How long a page may load after a step.
const LOAD: Duration = Duration::from_secs(8);
/// How many frames are looked into.
const FRAMES: usize = 20;

pub(super) struct Sheet {
    pub tab: Tab,
    /// By which the agent names it.
    pub number: u32,
    /// What the marks stand for, in the order of their numbers, and the mark of each element: its session and number.
    marked: HashMap<u32, Element>,
    marks: HashMap<(String, i64), u32>,
    next_mark: u32,
    shot: Option<Shot>,
}

impl Sheet {
    pub fn new(tab: Tab, number: u32) -> Self {
        Self {
            tab,
            number,
            marked: HashMap::new(),
            marks: HashMap::new(),
            next_mark: 1,
            shot: None,
        }
    }

    /// Where it is now, its title, and when its document began, which tells it from all others.
    pub fn place(&mut self) -> Result<(String, String, f64), String> {
        let about = "() => [location.href, document.title, performance.timeOrigin]";
        let about = self.tab.script(&self.tab.page(), about, &[])?;
        Ok((
            text(&about[0]),
            text(&about[1]),
            about[2].as_f64().unwrap_or_default(),
        ))
    }

    /// Gives the page time to react, and to load if it does.
    pub fn rest(&mut self) {
        self.tab.wait(REACT);
        if self.tab.is_loading() {
            self.tab.settle(LOAD);
        }
    }

    /// The page and the frames in it, each with the number of the element that holds it.
    fn frames(&mut self) -> Vec<(Frame, Option<(String, i64)>)> {
        self.tab.take_events();
        let mut found = vec![(self.tab.page(), None)];
        let mut at = 0;
        while at < found.len() && found.len() < FRAMES {
            let parent = found[at].0.clone();
            for frame in self.tab.children(&parent) {
                let owner = json!({ "frameId": frame.id });
                let owner = self.tab.call(&parent.session, "DOM.getFrameOwner", owner);
                if let Some(owner) = owner.ok().and_then(|owner| owner["backendNodeId"].as_i64()) {
                    found.push((frame, Some((parent.session.clone(), owner))));
                }
            }
            at += 1;
        }
        found
    }
}

/// Ends a sentence about an element.
const GONE: &str = "is no longer on the page; look at it again with `snapshot -i`";
