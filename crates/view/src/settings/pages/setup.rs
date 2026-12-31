//! What a new Riggy needs: the features the user wants, what belongs to them, and agents that know Riggy. Nearly everything here is on other pages too.

use godot::classes::DisplayServer;
use godot::classes::control::SizeFlags;
use godot::classes::text_server::AutowrapMode;
use godot::obj::Singleton;
use riggy_domain::settings::View;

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
    page.group("What Riggy does for your AI agents");
    page.add(&label(
        "Nothing is on until you switch it on, and you can change it at any time.",
        "Hint",
    ));
    telling(&mut page);
    web(&mut page);

    page.group("Voice");
    page.group_while(|desk| desk.settings().servers.speaking);
    speaking(&mut page);
    source(&mut page);
    voice(&mut page);

    place(&mut page);

    page.group("Browser for agents");
    page.group_while(|desk| desk.settings().servers.browsing);
    choice(&mut page);

    page.group("Your AI agents");
    page.group_while(|desk| !switched_on(desk).is_empty());
    page.add(&label(
        "Each agent has to know Riggy once. Start it anew afterwards.",
        "Hint",
    ));
    agents(&mut page, switched_on);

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

/// Whether agents tell the user what they do.
pub(super) fn telling(page: &mut Page) {
    page.switch(
        "Say what they do",
        "Your agents tell you in a sentence what they do, ask and have done. Riggy says it, shows it or both. The texts stay on this computer. The voice is an extra download",
        |s| &mut s.servers.speaking,
    );
    page.add(&label(
        "You neither hear nor see it yet: switch on \"Speech\", or choose a place where Riggy is shown.",
        "Hint",
    ));
    page.only_while(|desk| {
        let settings = desk.settings();
        settings.servers.speaking && !settings.speech.on && settings.view.shown == View::Off
    });
}

/// Whether agents can use web pages with Riggy's tools.
pub(super) fn web(page: &mut Page) {
    page.switch(
        "Read and use web pages",
        "Your agents read pages, and click and type in a browser of their own. Websites learn the same as when you visit them, such as your internet address",
        |s| &mut s.servers.browsing,
    );
}

/// The servers whose tools agents can use.
fn switched_on(desk: &Desk) -> Vec<Server> {
    let servers = desk.settings().servers;
    let speaking = || ("riggy", desk.offer().servers.speaking.clone());
    let parts = [
        servers.speaking.then(speaking),
        servers.browsing.then(|| browsing(desk)),
    ];
    parts.into_iter().flatten().collect()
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
