//! When Riggy starts by itself.

use crate::settings::rows::{Page, SharedDesk};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    starting(&mut page);
    page
}

pub(super) fn starting(page: &mut Page) {
    page.group("Riggy starts by itself");
    page.switch("At login", "Together with the desktop", |s| {
        &mut s.start.at_login
    });
    page.switch(
        "With the first agent",
        "As soon as an AI agent connects to it",
        |s| &mut s.start.with_agent,
    );
}
