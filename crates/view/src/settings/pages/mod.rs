//! One file per page.

mod about;
mod agents;
mod riggy;
mod speech;
mod start;
mod view;
mod words;

use super::rows::{Page, SharedDesk};

/// Builds a page whose controls change what lies on the desk.
type Builder = fn(SharedDesk) -> Page;

/// The pages in the order of the menu. The one with Riggy's colours also shows Riggy itself.
pub const PAGES: [(&str, Builder); 7] = [
    ("Speech", speech::page),
    ("Word list", words::page),
    (LOOK, riggy::page),
    ("View", view::page),
    ("Agents", agents::page),
    ("Start", start::page),
    ("About", about::page),
];
pub const LOOK: &str = "Riggy";
