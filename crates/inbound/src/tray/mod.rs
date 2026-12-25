//! The tray icon: the few things needed daily. Everything else is in the settings.

mod icon;
mod pages;

use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, ToolTip};
use riggy_domain::agent::ReadingPlace;
use riggy_domain::ports::Desktop;
use riggy_domain::settings::{Settings, View};
use riggy_domain::speech::ServerState;
use riggy_services::{Entry, Riggy};

use icon::{Icons, TrayState};

/// The room comes last.
const VIEWS: [(&str, View); 3] = [
    ("Off", View::Off),
    ("Mascot on the desktop", View::Mascot),
    ("Window", View::Window),
];
/// Where agents read pages, above all those where they may have used the user's sign-ins.
const PLACES: [(&str, ReadingPlace); 2] = [
    (
        "In the agent browser, with your sign-ins",
        ReadingPlace::AgentBrowser,
    ),
    ("Without your sign-ins", ReadingPlace::PrivateSession),
];
/// How often the tray looks for changes that did not come from its menu.
const WATCH: Duration = Duration::from_secs(2);

/// Shows the icon for as long as the core runs. Without a desktop that has a tray, Riggy works without it.
pub fn run(riggy: &Arc<Riggy>, desktop: &dyn Desktop) {
    let tray = RiggyTray {
        riggy: riggy.clone(),
        dark: desktop.dark(),
        icons: Icons::drawn(riggy.settings().view.look.holo_color),
    };
    // At login Riggy may start before the panel; the icon then appears together with it.
    let shown = tray
        .assume_sni_available(true)
        .spawn()
        .inspect_err(|err| eprintln!("riggy: no tray icon: {err}"));
    let Ok(handle) = shown else { return };
    while !handle.is_closed() {
        std::thread::sleep(WATCH);
        let dark = desktop.dark();
        let ring = riggy.settings().view.look.holo_color;
        handle.update(|tray: &mut RiggyTray| {
            tray.dark = dark;
            if tray.icons.ring != ring {
                tray.icons = Icons::drawn(ring);
            }
        });
    }
}

struct RiggyTray {
    riggy: Arc<Riggy>,
    icons: Icons,
    /// The icon has to be light.
    dark: bool,
}

impl RiggyTray {
    fn icon(&self) -> Vec<Icon> {
        let state = TrayState {
            speech: self.riggy.settings().speech.on,
            view: self.riggy.seen(),
        };
        self.icons.pick(state, self.dark)
    }

    fn show_browser(&self, url: Option<String>) {
        let riggy = self.riggy.clone();
        std::thread::spawn(move || riggy.show_browser(url.as_deref()));
    }

    /// What agents have read last, so that the user can check it; none before they have read anything. A click opens the page in the agent browser.
    fn pages_read(&self) -> Option<MenuItem<Self>> {
        let lists = PLACES.map(|(title, place)| (title, self.riggy.pages_read(place)));
        let agents: HashSet<&str> = lists
            .iter()
            .flat_map(|(_, entries)| entries.iter().map(|entry| entry.agent.as_str()))
            .collect();
        let entry = |entry: &Entry| {
            let url = entry.page.url.clone();
            let label = pages::label(entry, agents.len() > 1);
            action(&escaped(&label), "", move |tray| {
                tray.show_browser(Some(url.clone()));
            })
        };
        let mut items = Vec::new();
        for (title, entries) in lists.iter().filter(|(_, entries)| !entries.is_empty()) {
            items.push(heading((*title).into()));
            items.extend(entries.iter().map(entry));
        }
        (!items.is_empty()).then(|| submenu("Pages agents read", items))
    }

    /// How the speech does, and what the agent does if there is one.
    fn status(&self) -> Vec<String> {
        let speech = match self.riggy.server_state() {
            ServerState::Off => "Speech is off".into(),
            ServerState::Starting => "Speech is starting…".into(),
            ServerState::Ready => format!("Speaks as {}", self.riggy.settings().speech.voice),
            ServerState::Failed(reason) => format!("No speech: {reason}"),
        };
        let agent = self
            .riggy
            .shown()
            .map(|session| format!("{}: {}", session.name, session.state));
        std::iter::once(speech).chain(agent).collect()
    }
}

/// An underscore would mark the key that chooses the entry.
fn escaped(label: &str) -> String {
    label.replace('_', "__")
}

fn heading(label: String) -> MenuItem<RiggyTray> {
    StandardItem {
        label: escaped(&label),
        enabled: false,
        ..Default::default()
    }
    .into()
}

fn action(
    label: &str,
    icon: &str,
    activate: impl Fn(&mut RiggyTray) + Send + 'static,
) -> MenuItem<RiggyTray> {
    StandardItem {
        label: label.into(),
        icon_name: icon.into(),
        activate: Box::new(activate),
        ..Default::default()
    }
    .into()
}

/// A switch for the setting that `choice` finds.
fn switch(
    label: &str,
    settings: &Settings,
    choice: fn(&mut Settings) -> &mut bool,
) -> MenuItem<RiggyTray> {
    CheckmarkItem {
        label: label.into(),
        checked: *choice(&mut settings.clone()),
        activate: Box::new(move |tray: &mut RiggyTray| {
            tray.riggy.change_settings(|settings| {
                let on = choice(settings);
                *on = !*on;
            });
        }),
        ..Default::default()
    }
    .into()
}

fn submenu(label: &str, submenu: Vec<MenuItem<RiggyTray>>) -> MenuItem<RiggyTray> {
    SubMenu {
        label: label.into(),
        submenu,
        ..Default::default()
    }
    .into()
}

/// The views to choose from. Without a room there are only those before it.
fn views(shown: View, has_room: bool) -> MenuItem<RiggyTray> {
    let offered = VIEWS.iter().filter(|(_, view)| has_room || !view.is_room());
    RadioGroup {
        selected: VIEWS
            .iter()
            .position(|(_, view)| *view == shown)
            .unwrap_or_default(),
        select: Box::new(|tray: &mut RiggyTray, chosen| tray.riggy.show(VIEWS[chosen].1)),
        options: offered
            .map(|(label, _)| RadioItem {
                label: (*label).into(),
                ..Default::default()
            })
            .collect(),
    }
    .into()
}

impl ksni::Tray for RiggyTray {
    fn id(&self) -> String {
        "riggy".into()
    }

    fn title(&self) -> String {
        "Riggy".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Riggy".into(),
            description: self.status().join("\n"),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.riggy.toggle_view();
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let settings = self.riggy.settings();
        let mut items: Vec<_> = self.status().into_iter().map(heading).collect();
        items.extend([
            MenuItem::Separator,
            switch("Speech", &settings, |s| &mut s.speech.on),
            MenuItem::Separator,
            submenu(
                "View",
                vec![views(settings.view.shown, self.riggy.has_room())],
            ),
            switch("Click-through", &settings, |s| &mut s.view.click_through),
            MenuItem::Separator,
            submenu(
                "Start automatically",
                vec![
                    switch("At login", &settings, |s| &mut s.start.at_login),
                    switch("With the first AI agent", &settings, |s| {
                        &mut s.start.with_agent
                    }),
                ],
            ),
        ]);
        if self.riggy.has_browser() {
            items.push(action("Agent browser", "internet-web-browser", |tray| {
                tray.show_browser(None);
            }));
            items.extend(self.pages_read());
        }
        items.extend([
            action("Settings", "configure", |tray| {
                tray.riggy.open_settings();
            }),
            action("Quit", "application-exit", |_| std::process::exit(0)),
        ]);
        items
    }
}
