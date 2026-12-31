//! Searching the web: which search engines get the words.

use riggy_domain::messages::McpServer;
use riggy_domain::search::ENGINES;

use super::setup::{agents, finding};
use crate::settings::desk::Desk;
use crate::settings::entries::Server;
use crate::settings::rows::{Page, SharedDesk, label};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Web search");
    finding(&mut page);

    page.group("Search engines");
    page.group_while(is_on);
    page.add(&label(
        "One that blocks Riggy for a while is left out until it answers again.",
        "Hint",
    ));
    for engine in &ENGINES {
        let hint = if engine.is_first {
            "Asked every time"
        } else {
            "Asked when the others find little"
        };
        page.switch_for(
            engine.name,
            hint,
            |settings| settings.search.uses(engine.name),
            |settings, on| settings.search.set(engine.name, on),
        );
    }

    page.group("Tell your AI agents");
    page.group_while(is_on);
    page.add(&label(
        "Each agent has to know it once. Start it anew afterwards.",
        "Hint",
    ));
    agents(&mut page, |desk| vec![searching(desk)]);
    page
}

fn is_on(desk: &Desk) -> bool {
    desk.settings().servers.searching
}

/// Riggy's server for finding web pages.
pub(super) fn searching(desk: &Desk) -> Server {
    (McpServer::Searching, desk.offer().servers.searching.clone())
}
