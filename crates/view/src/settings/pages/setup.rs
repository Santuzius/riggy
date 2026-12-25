//! What a new Riggy needs: a voice, agents that know it, and where and when it shows itself. Nearly everything here is on other pages too.

use godot::classes::DisplayServer;
use godot::classes::control::SizeFlags;
use godot::classes::text_server::AutowrapMode;
use godot::obj::Singleton;

use super::browser::choice;
use super::speech::{source, speaking, voice};
use super::start::starting;
use super::view::place;
use crate::settings::desk::Desk;
use crate::settings::entries::{Entry, Server, entries};
use crate::settings::rows::{Page, SharedDesk, button, label};

/// How long a button says that it has done its work, in seconds.
const THANKS: f64 = 2.0;

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Voice");
    speaking(&mut page);
    source(&mut page);
    voice(&mut page);

    page.group("Your AI agents");
    page.add(&label(
        "Each agent has to know Riggy once. Start it anew afterwards.",
        "Hint",
    ));
    agents(&mut page, |desk| {
        let speaking = ("riggy", desk.offer().servers.speaking.clone());
        // Without agent-web-renderer the other one has no tools.
        let has_pages = desk.offer().browser.is_some();
        std::iter::once(speaking)
            .chain(has_pages.then(|| browsing(desk)))
            .collect()
    });

    page.group("Browser for agents");
    choice(&mut page);

    place(&mut page);
    starting(&mut page);

    page.end_group();
    let desk = page.desk();
    let mut finish = button("Finish", move || {
        desk.borrow_mut().change(|settings| settings.set_up = true);
    });
    finish.set_h_size_flags(SizeFlags::SHRINK_END);
    page.add(&finish);
    page.keep_fresh(move |desk| finish.set_visible(!desk.settings().set_up));
    page
}

/// Riggy's server for web pages.
pub(super) fn browsing(desk: &Desk) -> Server {
    ("riggy-browser", desk.offer().servers.browsing.clone())
}

/// What each agent has to be told, so that it knows these servers.
pub(super) fn agents(page: &mut Page, servers: fn(&Desk) -> Vec<Server>) {
    for number in 0..Entry::COUNT {
        agent(page, number, servers);
    }
}

/// What the agent with this number has to be told, and a button that copies it.
fn agent(page: &mut Page, number: usize, servers: fn(&Desk) -> Vec<Server>) {
    let mut text = label("", "Entry");
    text.set_autowrap_mode(AutowrapMode::ARBITRARY);
    let written = text.clone();
    let copy = button("Copy", || {});
    let pressed = copy.clone();
    copy.signals().pressed().connect(move || {
        DisplayServer::singleton().clipboard_set(&written.get_text());
        let mut button = pressed.clone();
        button.set_text("Copied");
        let timer = button.get_tree().create_timer(THANKS);
        timer.signals().timeout().connect_other(&button, |button| {
            button.set_text("Copy");
        });
    });
    let Entry { agent, place, .. } = &entries(&[])[number];
    page.row(agent, place, &copy);
    page.add_below(&text);
    page.keep_fresh(move |desk| {
        text.set_text(&entries(&servers(desk))[number].text);
    });
}
