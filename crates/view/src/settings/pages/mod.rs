//! One file per page.

mod about;
mod agents;
mod avatar;
mod browser;
mod fetching;
mod search;
mod setup;
mod skills;
mod speech;
mod start;
mod view;
mod vpn;
mod words;

use super::rows::{Page, SharedDesk};

/// Builds a page whose controls change what lies on the desk.
type Builder = fn(SharedDesk) -> Page;

/// The pages in the order of the menu. The one with Riggy's colours also shows Riggy itself.
pub const PAGES: [(&str, Builder); 12] = [
    ("Setup", setup::page),
    ("Speech", speech::page),
    ("Word list", words::page),
    (AVATAR, avatar::page),
    ("View", view::page),
    ("Agents", agents::page),
    ("Skills", skills::page),
    ("Search", search::page),
    ("Browser", browser::page),
    ("VPN", vpn::page),
    ("Start", start::page),
    ("About", about::page),
];
pub const AVATAR: &str = "Avatar";
/// The number of the page for the first start, and of the one that opens later.
pub const SETUP: usize = 0;
pub const EVERYDAY: usize = 1;
