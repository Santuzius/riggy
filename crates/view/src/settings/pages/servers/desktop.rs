//! Agents use programs with windows.

use riggy_domain::messages::McpServer;

use super::adding;
use crate::settings::rows::{Page, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Desktops for agents");
    page.switch(
        "Use programs with windows",
        "Each agent gets a desktop of its own that you neither see nor hear, and clicks and types there. It is no protection: what runs on it can reach your files and the network as you can. Needs KDE Plasma 6",
        |s| &mut s.servers.desktop,
    );
    adding(&mut page, McpServer::Desktop);
    page
}
