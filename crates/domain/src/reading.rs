//! Reading a web page: what a browser finds at an address, before a text for an agent is made of it.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::settings::BrowserSettings;
use crate::vpn::Way;

/// How Riggy reads pages.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ReadingSettings {
    /// How many seconds lie between two pages of the same website, whichever agents read them.
    pub pause: u32,
    /// Riggy looks for new plugins by itself.
    pub updates: bool,
    /// Riggy looks by itself for a new version of the browser for reading, if it has fetched one.
    pub browser_updates: bool,
}

impl Default for ReadingSettings {
    fn default() -> Self {
        Self {
            pause: 1,
            updates: false,
            browser_updates: false,
        }
    }
}

impl ReadingSettings {
    pub fn pause(&self) -> Duration {
        Duration::from_secs(self.pause.into())
    }
}

/// How a website wants to be visited.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manners {
    /// It wants one page at a time, together with all the websites that have this name, too.
    pub shared_by: Option<String>,
    /// The shortest time between two pages.
    pub pause: Duration,
    /// Only the agent browser gets in.
    pub in_agent_browser: bool,
}

/// One way of finding the text of a page, and what it has found.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extraction {
    /// Markdown.
    pub content: String,
    pub error: Option<String>,
}

/// What the three ways have found on the same page.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Extractions {
    pub defuddle: Extraction,
    pub readability: Extraction,
    pub whole: Extraction,
    /// What stands below the page, as Markdown. Only worth a look for whoever looks for something.
    pub footer: String,
    /// How many sidebars are missing in the whole page, since they were mostly links.
    pub dropped_sidebars: usize,
}

/// A link, a button or a setting in a menu.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub text: String,
    /// None for what is no link.
    #[serde(default)]
    pub address: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menu {
    pub label: String,
    pub entries: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Menus {
    /// The bar at the top of the page.
    pub top: Vec<Entry>,
    /// Those whose place in the text is marked with their number.
    pub others: Vec<Menu>,
}

/// A picture whose place in the text is marked with its number.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    /// What the page says about it; empty if it says nothing.
    pub text: String,
    /// How far down it is, in pixels from the top of the whole page.
    pub top: u32,
}

/// How many letters stand where on the page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Letters {
    pub text: usize,
    pub menus: usize,
    pub footer: usize,
    pub sidebars: usize,
    /// Questions about cookies and other windows in front of the page.
    pub banners: usize,
    /// What the page shows only after a click, if at all.
    pub hidden: usize,
}

/// What the text of a page cannot say.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counts {
    pub pictures: Vec<Picture>,
    /// Small ones, which have no mark in the text.
    pub symbols: usize,
    pub videos: usize,
    /// What can be filled in or chosen, and the buttons.
    pub fields: usize,
    pub buttons: usize,
    pub letters: Letters,
}

/// Where a section comes from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// The page itself.
    Page,
    /// Another page of the same list, by its number.
    Further(u32),
    /// A page within the page, by its address.
    Frame(String),
}

/// A document that the browser has shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Section {
    pub origin: Origin,
    /// A plugin has made the text, which is `found.whole` then and needs nothing added.
    pub is_from_plugin: bool,
    pub found: Extractions,
    pub menus: Menus,
    pub counts: Counts,
}

/// Where to go, and how.
#[derive(Clone, Copy, Debug)]
pub struct Visit<'a> {
    pub address: &'a str,
    /// How many pages of the list that begins there.
    pub pages: u32,
    /// The language in which websites are asked to answer, such as `de-DE`.
    pub language: &'a str,
    /// Go there in the agent browser of these settings, with the sign-ins that the user has made there. Otherwise nobody can tell who reads.
    pub agent_browser: Option<AgentVisit<'a>>,
    /// How the website is reached by the browser for reading.
    pub way: Way<'a>,
    /// A local page in Always mode. Public destinations use one of these VPNs or stay unreachable.
    pub local_vpns: Option<&'a [&'a str]>,
    /// Whether a page with this title only asks for a human. Some let the agent browser through after a while.
    pub is_check: fn(&str) -> bool,
}

#[derive(Clone, Copy, Debug)]
pub struct AgentVisit<'a> {
    pub settings: &'a BrowserSettings,
    /// The agent asked to read with the user's sign-ins.
    pub requested: bool,
}

/// The status of a website that wants the reader to slow down.
pub const TOO_MANY: u16 = 429;

/// Whether the website refused this reader.
pub fn is_refusal(status: u16) -> bool {
    matches!(status, 403 | 451)
}

/// Why nothing was loaded. The reasons have no full stop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// The VPN does not work.
    Vpn(String),
    /// The website does not answer or drops the connection, as some do with computers that they block.
    Silent(String),
    /// The website refused the request without a readable page.
    Refused(u16),
    /// A website returned HTTP 429 before its content could be read.
    TooOften,
    Other(String),
}

impl From<String> for Failure {
    fn from(reason: String) -> Self {
        Self::Other(reason)
    }
}

/// What is at an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loaded {
    /// Where the browser has ended up.
    pub address: String,
    pub title: String,
    /// The number with which the website has answered; 0 if there is none.
    pub status: u16,
    pub content: Content,
    /// What was done to see everything, and what did not work.
    pub notes: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Content {
    Sections {
        sections: Vec<Section>,
        /// The page as Markdown from the website itself.
        own_version: Option<String>,
    },
    /// The pages of a PDF file as text.
    Pdf(Vec<String>),
}

/// How large a part of a page is as a picture, in pixels. The present models of Claude and Codex take it without making it smaller.
pub const PART_WIDTH: u32 = 1280;
pub const PART_HEIGHT: u32 = 1900;

/// A page as pictures, from the top down.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pictures {
    /// Where the browser has ended up.
    pub address: String,
    pub title: String,
    /// The number with which the website has answered; 0 if there is none.
    pub status: u16,
    /// JPEG files.
    pub parts: Vec<Vec<u8>>,
    /// How many parts the whole page has; more than there are here if it is very long.
    pub all: u32,
}
