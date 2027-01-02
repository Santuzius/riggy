//! Which agents the user works with, when Riggy starts and wakes by itself, and the settings as a whole.

use riggy_domain::settings::Colours;

use super::{riggies, whole};
use crate::settings::rows::{Page, SharedDesk};

const COLOURS: [(&str, Colours); 3] = [
    ("Like the system", Colours::System),
    ("Light", Colours::Light),
    ("Dark", Colours::Dark),
];

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Your Riggies");
    riggies::switches(&mut page);
    page.group("Start");
    at_login(&mut page);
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
    page.group("Appearance");
    page.choice(
        "Colours",
        "Of the text bubbles and the settings",
        &COLOURS,
        |s| &mut s.view.colors,
    );
    page.group("All settings");
    whole::set_up_again(&mut page);
    whole::export(&mut page);
    whole::import(&mut page);
    whole::reset(&mut page);
    page
}

pub fn at_login(page: &mut Page) {
    page.switch(
        "At login",
        "Riggy's icon comes with the desktop. The first AI agent starts Riggy in any case",
        |s| &mut s.start.at_login,
    );
}
