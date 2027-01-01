//! Searching the web: which search engines get the words, and whether the user searches with Riggy too.

use godot::classes::control::SizeFlags;
use godot::classes::{HBoxContainer, Os};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::search::{ENGINES, PageState};

use super::fetching::{Part, fetching};
use super::setup::{agents, finding};
use crate::settings::desk::Desk;
use crate::settings::entries::Server;
use crate::settings::rows::{Page, SharedDesk, button, label};

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Web search");
    finding(&mut page);
    page.switch(
        "Update it by itself",
        "Riggy asks GitHub once a day for a new version. Search engines change their pages often, and an old version finds less and less",
        |s| &mut s.search.updates,
    );
    page.only_while(|desk| is_on(desk) || in_browser(desk));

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

    page.group("Search engines for your AI agents");
    page.group_while(is_on);
    page.add(&label(
        "One that blocks Riggy for a while is left out until it answers again.",
        "Hint",
    ));
    for engine in &ENGINES {
        let hint = if engine.is_first {
            "Asked every time"
        } else {
            "Asked when the ones above find little"
        };
        page.switch_for(
            engine.name,
            hint,
            |settings| settings.search.uses(engine.name),
            |settings, on| settings.search.set(engine.name, on),
        );
    }

    page.group("VPN for the search");
    page.group_while(is_on);
    vpn(&mut page);

    page.group("Tell your AI agents");
    page.group_while(is_on);
    page.add(&label(
        "Each agent has to know it once. Start it anew afterwards.",
        "Hint",
    ));
    agents(&mut page, |desk| vec![searching(desk)]);
    page
}

/// The way around search engines that block this computer.
fn vpn(page: &mut Page) {
    page.add(&label(
        "Search engines sometimes block your computer for a while. Riggy can then ask them through a VPN. Only these searches go through it, nothing else on your computer.",
        "Hint",
    ));
    page.text(
        "WireGuard file",
        "From your VPN provider. At Proton VPN: Downloads, then WireGuard configuration",
        "~/Downloads/vpn.conf",
        |s| &mut s.search.vpn.file,
    );
    let mut state = label("", "Hint");
    page.add_below(&state);
    page.keep_fresh(move |desk| {
        let fault = desk.offer().vpn_fault.as_ref();
        state.set_visible(fault.is_some());
        let told = fault.map(|fault| format!("The VPN cannot be used: {fault}."));
        state.set_text(&told.unwrap_or_default());
    });
    page.switch(
        "Use it without asking",
        "When this is off, your agents ask you before they search through the VPN",
        |s| &mut s.search.vpn.by_itself,
    );
    page.only_while(|desk| !desk.settings().search.vpn.file.trim().is_empty());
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
pub(super) fn program(page: &mut Page) {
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

pub(super) fn is_on(desk: &Desk) -> bool {
    desk.settings().servers.searching
}

/// Riggy's server for finding web pages.
pub(super) fn searching(desk: &Desk) -> Server {
    (McpServer::Searching, desk.offer().servers.searching.clone())
}
