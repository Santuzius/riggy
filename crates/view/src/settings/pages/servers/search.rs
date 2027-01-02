//! Searching the web: which search engines get the words, and whether the user searches with Riggy too.

use godot::classes::control::SizeFlags;
use godot::classes::{CheckButton, HBoxContainer, Os};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::search::{ENGINES, Engine, PageState, SOURCES};
use riggy_domain::settings::Settings;
use riggy_domain::vpn::{VpnUse, Way, vpn_name};

use super::adding;
use crate::settings::desk::Desk;
use crate::settings::pages::fetching::{Part, fetching};
use crate::settings::rows::{Page, SharedDesk, button, label, option_button};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Web search");
    switch(&mut page);
    program(&mut page);
    page.only_while(is_on);
    page.switch(
        "Update it by itself",
        "Riggy asks GitHub once a day for a new version. Search engines change their pages often, and an old version finds less and less",
        |s| &mut s.search.updates,
    );
    page.only_while(|desk| is_on(desk) || in_browser(desk));

    adding(&mut page, McpServer::Searching);

    page.group("Search engines for your AI agents");
    page.group_while(is_on);
    page.add(&label(
        "All that are on are asked every time. If one blocks Riggy, it is asked through your VPN, as you have set it under \"VPN\". Without a VPN it is left out until it answers again.",
        "Hint",
    ));
    for engine in ENGINES.iter().filter(|engine| engine.warning.is_none()) {
        page.switch_for(
            engine.name,
            "",
            |settings| settings.search.uses(engine.name),
            |settings, on| settings.search.set(engine.name, on),
        );
    }
    page.add(&label(
        "Switch on the next ones only if you have their permission: Riggy assumes that you do. Each is asked only in the way you choose.",
        "Hint",
    ));
    for engine in &ENGINES {
        warned(&mut page, engine);
    }

    page.group("Papers and books for your AI agents");
    page.group_while(is_on);
    page.add(&label(
        "All that are on are asked when an agent searches for something scientific.",
        "Hint",
    ));
    for source in SOURCES.iter().filter(|source| source.warning.is_none()) {
        page.switch_for(
            source.name,
            "",
            |settings| settings.search.uses(source.name),
            |settings, on| settings.search.set(source.name, on),
        );
    }
    page.add(&label(
        "Switch on Google Scholar and Semantic Scholar only if you have their permission: Riggy assumes that you do. Each of the next ones is asked only in the way you choose.",
        "Hint",
    ));
    for source in &SOURCES {
        warned(&mut page, source);
    }

    page.group("Your own searches");
    page.switch(
        "Search in your browser too",
        "Opens SearXNG's own page on this computer, without ads or an account. It runs only while you or your agents search",
        |s| &mut s.search.in_browser,
    );
    // Without agents that search it is not further up.
    program(&mut page);
    page.only_while(|desk| in_browser(desk) && !is_on(desk));
    own_page(&mut page);
    page.only_while(in_browser);
    page
}

/// Whether agents search the web.
pub fn switch(page: &mut Page) {
    page.switch(
        "Search the web",
        "Your agents ask several search engines at once, without an account. These learn the words and your internet address",
        |s| &mut s.servers.searching,
    );
}

/// The switch of an engine with a warning, and the way in which it is asked while it is on.
fn warned(page: &mut Page, engine: &'static Engine) {
    let Some(warning) = engine.warning else {
        return;
    };
    let mut way = option_button();
    let mut switch = CheckButton::new_alloc();
    let desk = page.desk();
    way.signals().item_selected().connect(move |chosen| {
        desk.borrow_mut().change(|settings| {
            let choices = choices(settings, engine.name);
            let Some((_, choice)) = choices.into_iter().nth(chosen as usize) else {
                return;
            };
            match choice {
                Choice::Direct => drop(settings.search.ways.remove(engine.name)),
                Choice::Vpn(file) => drop(settings.search.ways.insert(engine.name.into(), file)),
                Choice::Gone => {}
            }
        });
    });
    let desk = page.desk();
    switch.signals().toggled().connect(move |on| {
        desk.borrow_mut()
            .change(|settings| settings.search.set(engine.name, on));
    });
    let mut controls = HBoxContainer::new_alloc();
    controls.add_child(&way);
    controls.add_child(&switch);
    page.row(engine.name, warning, &controls);
    let mut state = label("", "Hint");
    page.add_below(&state);
    let mut before = None;
    page.keep_fresh(move |desk| {
        let settings = desk.settings();
        let is_used = settings.search.uses(engine.name);
        switch.set_pressed_no_signal(is_used);
        let choices = choices(settings, engine.name);
        way.set_visible(is_used && choices.len() > 1);
        let present = match settings.search.way(engine.name, &settings.vpn) {
            Some(Way::Direct) => Choice::Direct,
            Some(Way::Vpn(file)) => Choice::Vpn(file.into()),
            None => Choice::Gone,
        };
        let fault = match &present {
            Choice::Vpn(file) => {
                let mut faults = desk.offer().vpn_faults.iter();
                let fault = faults.find(|(known, _)| known == file);
                fault.map(|(_, fault)| format!("Its VPN cannot be used: {fault}."))
            }
            Choice::Gone => Some("Choose a way: its VPN is no longer on the page \"VPN\".".into()),
            Choice::Direct => None,
        };
        let fault = fault.filter(|_| is_used);
        state.set_visible(fault.is_some());
        state.set_text(&fault.unwrap_or_default());
        let chosen = choices.iter().position(|(_, choice)| *choice == present);
        let now = Some((choices, chosen));
        if before == now {
            return;
        }
        before = now;
        way.clear();
        for (number, (name, choice)) in before.iter().flat_map(|(all, _)| all).enumerate() {
            way.add_item(name);
            way.set_item_disabled(number as i32, *choice == Choice::Gone);
        }
        way.select(chosen.map_or(-1, |number| number as i32));
    });
}

/// How the user wants an engine with a warning to be asked.
#[derive(Clone, PartialEq)]
enum Choice {
    Direct,
    Vpn(String),
    /// Through a VPN that is no longer there.
    Gone,
}

/// What there is to choose from for this engine, with the names the user sees.
fn choices(settings: &Settings, engine: &str) -> Vec<(String, Choice)> {
    let is_gone = settings.search.way(engine, &settings.vpn).is_none();
    let gone = is_gone.then(|| ("No VPN".into(), Choice::Gone));
    let is_free = settings.vpn.usage != VpnUse::Always;
    let direct = is_free.then(|| ("Direct".into(), Choice::Direct));
    let files = settings.vpn.files().into_iter();
    let files = files.map(|file| (vpn_name(file).into(), Choice::Vpn(file.into())));
    gone.into_iter().chain(direct).chain(files).collect()
}

/// Where the page is on which the user can search, and the button that opens it.
fn own_page(page: &mut Page) {
    let mut state = label("", "Hint");
    state.set_h_size_flags(SizeFlags::EXPAND_FILL);
    state.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let desk = page.desk();
    let mut open = button("Open", move || {
        let address = address(&desk.borrow());
        Os::singleton().shell_open(&address);
    });
    let mut line = HBoxContainer::new_alloc();
    line.add_child(&state);
    line.add_child(&open);
    page.add(&line);
    page.keep_fresh(move |desk| {
        let port = desk.settings().search.port;
        let page = &desk.offer().search_page;
        state.set_text(&match page {
            PageState::Blocked(reason) => format!(
                "Port {port} cannot be used: {reason}. Riggy tries it again every few seconds."
            ),
            _ => format!(
                "Your page is {}. You choose its search engines there, under \"Preferences\".",
                address(desk)
            ),
        });
        open.set_visible(*page == PageState::Open);
    });
}

fn address(desk: &Desk) -> String {
    format!("http://localhost:{}", desk.settings().search.port)
}

fn in_browser(desk: &Desk) -> bool {
    desk.settings().search.in_browser
}

/// Whether the program that asks the search engines is here, or how far it is.
pub fn program(page: &mut Page) {
    fetching(page, |desk| {
        let part = Part {
            name: "SearXNG",
            of_system: "The program for it, SearXNG, is part of your system.",
            missing: "The program for it, SearXNG, is still to be downloaded from GitHub, about 50 MB.",
            start: Request::UpdateSearch,
            stop: Request::StopSearchUpdate,
        };
        part.stand(&desk.offer().search)
    });
}

fn is_on(desk: &Desk) -> bool {
    desk.settings().servers.searching
}
