//! Agents use programs with windows.

use riggy_domain::messages::McpServer;

use super::adding;
use crate::settings::rows::{Page, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Desktops for agents");
    switch(&mut page);
    adding(&mut page, McpServer::Desktop);
    page
}

/// Whether agents use programs with windows, and what that means.
pub fn switch(page: &mut Page) {
    page.switch(
        "Use programs with windows",
        "Each agent gets a desktop of its own that you neither see nor hear, and clicks and types there. Needs KDE Plasma 6",
        |s| &mut s.servers.desktop,
    );
    page.warning("It is no protection: what runs there can reach your files, the network and your accounts as you can.");
}
