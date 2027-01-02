//! The browser for the agents. Its settings are kept next to its profiles, so the core is asked for every change.

use godot::classes::control::SizeFlags;
use godot::classes::{CheckButton, HBoxContainer, HSeparator, Os, Timer, VBoxContainer};
use godot::obj::Singleton;
use godot::prelude::*;
use riggy_domain::agent_browser::{BrowserChange, BrowserChoices, NONE};
use riggy_domain::messages::{McpServer, Request};
use riggy_domain::packs::Present;

use super::adding;
use crate::settings::desk::Desk;
use crate::settings::pages::fetching::{Part, fetching};
use crate::settings::rows::{Page, Scale, SharedDesk, button, label, option_button, row};

const VIVALDI: &str = "https://vivaldi.com/download/";
/// While something is missing that the user may be installing, the page looks for it this often, in seconds.
const LOOK: f64 = 5.0;

pub fn page(desk: SharedDesk) -> Page {
    let mut page = Page::new(desk);
    page.group("Web pages");
    switch(&mut page);

    adding(&mut page, McpServer::Browsing);

    page.group("Reading");
    page.group_while(is_on);
    let pause = Scale {
        from: 0.0,
        to: 10.0,
        step: 1.0,
        written: |value| format!("{value:.0} s"),
    };
    page.slider_for(
        "Pause between two pages",
        "Of the same website, for all agents together, so that it does not lock you out",
        pause,
        |settings| settings.reading.pause as f32,
        |settings, pause| settings.reading.pause = pause as u32,
    );

    page.group("Browser for reading");
    page.group_while(|desk| is_on(desk) && desk.offer().reader.present != Present::OfSystem);
    page.add(&label(
        "Agents read pages with a browser that has no window and knows nothing of you. Riggy can use Chrome, Chromium, Brave or Edge for that, but this computer has none of them.",
        "Hint",
    ));
    reader(&mut page);
    page.switch(
        "Update it by itself",
        "Riggy asks Google once a day for a new version. They also close security holes",
        |s| &mut s.reading.browser_updates,
    );

    page.group("Plugins for websites");
    page.group_while(is_on);
    page.add(&label(
        "With them, agents get more from some websites, such as whole lists from shops and job portals. They work only in pages, never with your files.",
        "Hint",
    ));
    fetching(&mut page, |desk| {
        let part = Part {
            name: "Plugins of",
            of_system: "They are part of your system.",
            missing: "They are still to be downloaded from GitHub.",
            start: Request::UpdatePlugins,
            stop: Request::StopPluginsUpdate,
        };
        part.stand(&desk.offer().plugins)
    });
    page.switch(
        "Update them by themselves",
        "Riggy asks GitHub once a day for new ones. Websites change, and some plugins are removed",
        |s| &mut s.reading.updates,
    );

    page.group("Browser for agents");
    page.group_while(is_on);
    choice(&mut page);
    let desk = page.desk();
    let mut open = page.button(
        "Sign in to websites",
        "Agents can then use them with your account",
        "Open the browser",
        move || desk.borrow_mut().ask(Request::ShowBrowser),
    );
    hiding(&mut page);
    page.keep_fresh(move |desk| {
        let in_use = desk.offer().browser.as_ref().and_then(|b| b.in_use());
        open.set_disabled(in_use.is_none_or(|key| key == NONE));
    });

    page.group("Extensions of this browser");
    page.group_while(is_on);
    page.add(&label(
        "A change counts from the next start of the browser, which ends by itself when no agent needs it.",
        "Hint",
    ));
    extensions(&mut page);
    page
}

/// Whether agents read and use web pages.
pub fn switch(page: &mut Page) {
    page.switch(
        "Read and use web pages",
        "Your agents read pages, and click and type in a browser of their own. Websites learn the same as when you visit them, such as your internet address",
        |s| &mut s.servers.browsing,
    );
}

/// Whether the browser that reads pages is here, or how far it is.
pub fn reader(page: &mut Page) {
    fetching(page, |desk| {
        let part = Part {
            name: "Chrome",
            of_system: "It is part of your system.",
            missing: "It is still to be downloaded from Google, whose terms of service apply to it.",
            start: Request::UpdateReader,
            stop: Request::StopReaderUpdate,
        };
        part.stand(&desk.offer().reader)
    });
}

fn is_on(desk: &Desk) -> bool {
    desk.settings().servers.browsing
}

/// Which browser the agents get, and what is missing for it.
fn choice(page: &mut Page) {
    let mut browsers = option_button();
    let desk = page.desk();
    browsers.signals().item_selected().connect(move |chosen| {
        let mut desk = desk.borrow_mut();
        let keys = keys(desk.offer().browser.as_ref());
        if let Some((key, _)) = keys.into_iter().nth(chosen as usize) {
            desk.ask(Request::ChangeBrowser(BrowserChange::Use(key)));
        }
    });
    page.row(
        "Browser",
        "Agents click, type and use your sign-ins in it. It has a profile of its own, separate from your own browser. Without one they can only read pages",
        &browsers,
    );
    page.keep_fresh(move |desk| {
        let choices = desk.offer().browser.as_ref();
        let keys = keys(choices);
        let shown =
            (0..browsers.get_item_count()).map(|item| browsers.get_item_text(item).to_string());
        if !keys
            .iter()
            .map(|(_, name)| name)
            .eq(shown.collect::<Vec<_>>().iter())
        {
            browsers.clear();
            for (_, name) in &keys {
                browsers.add_item(name.as_str());
            }
        }
        let in_use = choices.and_then(BrowserChoices::in_use);
        let chosen = keys
            .iter()
            .position(|(key, _)| Some(key.as_str()) == in_use);
        browsers.select(chosen.map_or(-1, |number| number as i32));
        browsers.set_disabled(choices.is_none());
    });
    missing(page);
}

/// The keys and names in the list, with a chosen browser that is no longer installed.
fn keys(choices: Option<&BrowserChoices>) -> Vec<(String, String)> {
    let Some(choices) = choices else {
        return Vec::new();
    };
    let installed = choices.browsers.iter();
    let mut keys: Vec<_> = installed
        .map(|browser| (browser.key.clone(), browser.name.clone()))
        .collect();
    keys.push((NONE.into(), "None".into()));
    if let Some(key) = &choices.browser
        && key != NONE
        && !choices.has(key)
    {
        keys.push((key.clone(), format!("{key} (not installed)")));
    }
    keys
}

/// What the user can install, and a button that leads there.
fn missing(page: &mut Page) {
    let mut state = label("", "Hint");
    state.set_h_size_flags(SizeFlags::EXPAND_FILL);
    state.set_v_size_flags(SizeFlags::SHRINK_CENTER);
    let mut get = button("", || {
        Os::singleton().shell_open(VIVALDI);
    });
    let mut look = Timer::new_alloc();
    look.set_wait_time(LOOK);
    look.set_autostart(true);
    let (desk, shown) = (page.desk(), get.clone());
    look.signals().timeout().connect(move || {
        if shown.is_visible_in_tree() {
            desk.borrow_mut().ask(Request::LookForBrowsers);
        }
    });
    let mut line = HBoxContainer::new_alloc();
    line.add_child(&state);
    line.add_child(&get);
    line.add_child(&look);
    page.add(&line);
    page.keep_fresh(move |desk| {
        let (written, act) = match &desk.offer().browser {
            None => ("Riggy cannot read what was chosen about the browser.", ""),
            Some(choices) if choices.has("vivaldi") => (
                "Vivaldi, Chrome, Edge, Brave and Chromium work. A change counts from the next start.",
                "",
            ),
            Some(choices) if choices.browsers.is_empty() => (
                "There is no browser here that agents could use. Riggy finds Vivaldi as soon as it is installed.",
                "Get Vivaldi",
            ),
            Some(_) => (
                "To keep agents out of your own browser altogether, install another one for them. Riggy finds it as soon as it is there.",
                "Get Vivaldi",
            ),
        };
        state.set_text(written);
        get.set_text(act);
        get.set_visible(!act.is_empty());
    });
}

/// Whether the browser's window is in the taskbar, where that can be chosen.
fn hiding(page: &mut Page) {
    let mut control = CheckButton::new_alloc();
    let desk = page.desk();
    control.signals().toggled().connect(move |on| {
        let change = BrowserChange::HideFromTaskbar(on);
        desk.borrow_mut().ask(Request::ChangeBrowser(change));
    });
    page.row(
        "Hide from the taskbar",
        "Works on KDE Plasma. The entry \"Agent browser\" in the menu of the tray icon opens it",
        &control,
    );
    page.keep_fresh(move |desk| {
        let hidden = desk
            .offer()
            .browser
            .as_ref()
            .and_then(|b| b.hidden_from_taskbar);
        control.set_pressed_no_signal(hidden == Some(true));
        control.set_disabled(hidden.is_none());
    });
}

/// A switch for each extension that Riggy knows.
fn extensions(page: &mut Page) {
    let mut rows = VBoxContainer::new_alloc();
    rows.set_theme_type_variation("Rows");
    page.add(&rows);
    let desk = page.desk();
    let mut switches: Vec<(String, Gd<CheckButton>)> = Vec::new();
    page.keep_fresh(move |present: &Desk| {
        let choices = present.offer().browser.as_ref();
        let extensions = choices.map_or(&[][..], |choices| &choices.extensions);
        let are_shown = extensions
            .iter()
            .map(|extension| &extension.key)
            .eq(switches.iter().map(|(key, _)| key));
        if !are_shown {
            for mut old in rows.get_children().iter_shared() {
                old.queue_free();
            }
            switches.clear();
            for extension in extensions {
                let control = CheckButton::new_alloc();
                let (desk, key) = (desk.clone(), extension.key.clone());
                control.signals().toggled().connect(move |on| {
                    let key = key.clone();
                    let change = BrowserChange::Extension { key, on };
                    desk.borrow_mut().ask(Request::ChangeBrowser(change));
                });
                if !switches.is_empty() {
                    rows.add_child(&HSeparator::new_alloc());
                }
                rows.add_child(&row(
                    &extension.name,
                    &sentence(&extension.purpose),
                    &control,
                ));
                switches.push((extension.key.clone(), control));
            }
        }
        for (extension, (_, control)) in extensions.iter().zip(&mut switches) {
            control.set_pressed_no_signal(extension.on);
        }
    });
}

/// `text` with a capital letter at its beginning.
fn sentence(text: &str) -> String {
    let mut letters = text.chars();
    let first = letters.next().map(|letter| letter.to_uppercase());
    first.into_iter().flatten().chain(letters).collect()
}
