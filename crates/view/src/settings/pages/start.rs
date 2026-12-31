//! When Riggy starts and wakes by itself.

use crate::settings::rows::{Page, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    starting(&mut page);
    page
}

pub(super) fn starting(page: &mut Page) {
    page.group("Riggy wakes up");
    page.group_while(|desk| desk.settings().servers.speaking);
    page.switch(
        "With a greeting",
        "Riggy comes when you greet an AI agent and goes when you say goodbye",
        |s| &mut s.start.with_greeting,
    );
    page.switch(
        "With the first agent",
        "Also without a greeting, as soon as an AI agent has something to say",
        |s| &mut s.start.with_agent,
    );
    page.group("Start");
    page.switch(
        "At login",
        "Riggy's icon comes with the desktop. The first AI agent starts Riggy in any case",
        |s| &mut s.start.at_login,
    );
}
