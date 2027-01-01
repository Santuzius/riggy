//! Searching the web: which search engines get the words, and whether the user searches with Riggy too.

use godot::classes::control::SizeFlags;
use godot::classes::{HBoxContainer, Os};
use godot::obj::{NewAlloc, Singleton};
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::search::{ENGINES, PageState, SearchProgram, Update};

use super::fetching::{Stand, fetching};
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
    page.only_while(|desk| (is_on(desk) || in_browser(desk)) && is_own(desk));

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
        let (version, update) = match &desk.offer().search {
            SearchProgram::OfSystem => {
                return Stand::new(
                    "The program for it, SearXNG, is part of your system and is updated with it.",
                    None,
                );
            }
            SearchProgram::Own { version, update } => (version, update),
        };
        let stop = Some(("Stop", Request::StopSearchUpdate));
        let act = |text| Some((text, Request::UpdateSearch));
        match (update, version) {
            (Update::Asking, _) => Stand::new("Looking for the newest version…", stop),
            (Update::Coming { here, whole }, _) => {
                Stand::coming(*here, *whole, Request::StopSearchUpdate)
            }
            (Update::Trying, _) => Stand::new("Unpacking and trying it…", None),
            (Update::Failed(reason), None) => Stand::new(
                format!("The download did not work: {reason}."),
                act("Try again"),
            ),
            (Update::Failed(reason), Some(version)) => Stand::new(
                format!("The update did not work: {reason}. Version {version} is still in use."),
                act("Try again"),
            ),
            (_, None) => Stand::new(
                "The program for it, SearXNG, is still to be downloaded from GitHub, about 50 MB.",
                act("Download"),
            ),
            (Update::Newest, Some(version)) => {
                Stand::new(format!("SearXNG {version}, the newest version."), None)
            }
            (Update::None, Some(version)) => {
                Stand::new(format!("SearXNG {version}."), act("Update"))
            }
        }
    });
}

/// Whether Riggy has to look after the program, and not the system.
fn is_own(desk: &Desk) -> bool {
    desk.offer().search != SearchProgram::OfSystem
}

pub(super) fn is_on(desk: &Desk) -> bool {
    desk.settings().servers.searching
}

/// Riggy's server for finding web pages.
pub(super) fn searching(desk: &Desk) -> Server {
    (McpServer::Searching, desk.offer().servers.searching.clone())
}
