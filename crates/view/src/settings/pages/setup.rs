//! What a new Riggy needs: the features the user wants, what belongs to them, and agents that know Riggy. Nearly everything here is on other pages too.

use godot::classes::control::SizeFlags;
use godot::classes::text_server::AutowrapMode;
use godot::classes::{Button, DisplayServer, HBoxContainer};
use godot::obj::{Gd, NewAlloc, Singleton};
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::settings::View;

use super::browser::choice;
use super::search::{is_on, program};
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
    finding(&mut page);
    web(&mut page);
    skills(&mut page);
    work(&mut page);
    windows(&mut page);

    page.group("Voice");
    page.group_while(|desk| desk.settings().servers.speaking);
    speaking(&mut page);
    source(&mut page);
    voice(&mut page);

    place(&mut page);

    page.group("Browser for agents");
    page.group_while(|desk| desk.settings().servers.browsing);
    choice(&mut page);

    entering(&mut page);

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

/// Whether agents can search the web with Riggy.
pub(super) fn finding(page: &mut Page) {
    page.switch(
        "Search the web",
        "Your agents ask several search engines at once, without an account. These learn the words and your internet address",
        |s| &mut s.servers.searching,
    );
    program(page);
    page.only_while(is_on);
}

/// Whether agents can use web pages with Riggy's tools.
pub(super) fn web(page: &mut Page) {
    page.switch(
        "Read and use web pages",
        "Your agents read pages, and click and type in a browser of their own. Websites learn the same as when you visit them, such as your internet address",
        |s| &mut s.servers.browsing,
    );
}

/// Whether agents can load the user's skills.
pub(super) fn skills(page: &mut Page) {
    page.switch(
        "Load your skills",
        "Every agent gets the same instructions for certain tasks, from a folder of yours, and loads them when it needs them",
        |s| &mut s.servers.library,
    );
}

/// Whether agents can hand work to each other.
pub(super) fn work(page: &mut Page) {
    page.switch(
        "Hand work to each other",
        "Start another agent yourself and write \"Work for the Riggy Collective\" to it. The employer, which is one agent of your choice, can then send it tasks and gets its reports",
        |s| &mut s.servers.delegating,
    );
}

/// Whether agents can use programs with windows.
pub(super) fn windows(page: &mut Page) {
    page.switch(
        "Use programs with windows",
        "Each agent gets a desktop of its own that you neither see nor hear, and clicks and types there. It is no protection: what runs on it can reach your files and the network as you can. Needs KDE Plasma 6",
        |s| &mut s.servers.desktop,
    );
}

/// Says on the page of a single feature where the entries for the agents are.
pub(super) fn entries_elsewhere(page: &mut Page) {
    page.add(&label(
        "An agent can use this once it has Riggy's entry for it, which is on the page \"Agents\".",
        "Hint",
    ));
}

/// What each agent has to be told, so that it knows the servers that are switched on.
pub(super) fn entering(page: &mut Page) {
    page.group("Your AI agents");
    page.group_while(|desk| !switched_on(desk).is_empty());
    page.add(&label(
        "Each agent has to know Riggy once, and once more after you have switched on another feature. Start it anew afterwards.",
        "Hint",
    ));
    for number in 0..Entry::COUNT {
        agent(page, number);
    }
}

/// The servers whose tools agents can use, with the commands that start them.
fn switched_on(desk: &Desk) -> Vec<Server> {
    let (on, starts) = (desk.settings().servers, &desk.offer().servers);
    let servers = [
        (on.speaking, McpServer::Speaking, &starts.speaking),
        (on.searching, McpServer::Searching, &starts.searching),
        (on.browsing, McpServer::Browsing, &starts.browsing),
        (on.library, McpServer::Library, &starts.library),
        (on.delegating, McpServer::Delegating, &starts.delegating),
        (on.desktop, McpServer::Desktop, &starts.desktop),
    ];
    let servers = servers.into_iter().filter(|(is_on, ..)| *is_on);
    servers
        .map(|(_, server, start)| (server, start.clone()))
        .collect()
}

/// What the agent with this number has to be told, a button that copies it, and one that enters it where Riggy can do this.
fn agent(page: &mut Page, number: usize) {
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
    let Entry {
        agent,
        program,
        place,
        ..
    } = &entries(&[])[number];
    let mut buttons = HBoxContainer::new_alloc();
    if let Some(program) = *program {
        buttons.add_child(&enter(page, program));
    }
    buttons.add_child(&copy);
    page.row(agent, place, &buttons);
    page.add_below(&text);
    if let Some(program) = *program {
        let mut outcome = label("", "Hint");
        page.add_below(&outcome);
        page.keep_fresh(move |desk| {
            let told = desk.entered(program);
            outcome.set_text(told.unwrap_or_default());
            outcome.set_visible(told.is_some());
        });
    }
    page.keep_fresh(move |desk| {
        text.set_text(&entries(&switched_on(desk))[number].text);
    });
}

/// A button that enters these servers into the agent, by the command that is shown. Without this command there is none.
fn enter(page: &mut Page, agent: AgentProgram) -> Gd<Button> {
    let desk = page.desk();
    let enter = button("Enter it", move || {
        let mut desk = desk.borrow_mut();
        let servers = switched_on(&desk).into_iter().map(|(server, _)| server);
        let servers = servers.collect();
        desk.ask(Request::Enter { agent, servers });
    });
    let mut shown = enter.clone();
    page.keep_fresh(move |desk| shown.set_visible(desk.offer().agents.contains(&agent)));
    enter
}
