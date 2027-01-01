//! Agents load the user's skills.

use riggy_domain::messages::McpServer;

use super::adding;
use crate::settings::rows::{Page, SharedDesk, label};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Skills for agents");
    page.switch(
        "Load your skills",
        "Every agent gets the same instructions for certain tasks, from a folder of yours, and loads them when it needs them",
        |s| &mut s.servers.library,
    );
    page.add(&label(
        "The folder and when agents get each skill are under \"Skills\" in the menu.",
        "Hint",
    ));
    page.only_while(|desk| desk.settings().servers.library);
    adding(&mut page, McpServer::Library);
    page
}
