//! The tray icon: the few things needed daily. Everything else is in the settings.

mod icon;

use std::sync::Arc;
use std::time::Duration;

use ksni::blocking::TrayMethods;
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, ToolTip};
use riggy_domain::ports::Desktop;
use riggy_domain::settings::{Settings, View};
use riggy_domain::speech::ServerState;
use riggy_services::Riggy;

use icon::{Icons, TrayState};

/// The room comes last.
const VIEWS: [(&str, View); 3] = [
    ("Off", View::Off),
    ("Mascot on the desktop", View::Mascot),
    ("Window", View::Window),
];
/// How often the tray looks for changes that did not come from its menu.
const WATCH: Duration = Duration::from_secs(2);

/// Shows the icon for as long as the core runs. Without a desktop that has a tray, Riggy works without it. `quit` ends Riggy.
pub fn run(riggy: &Arc<Riggy>, desktop: &dyn Desktop, quit: fn()) {
    let tray = RiggyTray {
        riggy: riggy.clone(),
        quit,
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
    quit: fn(),
    icons: Icons,
    /// The icon has to be light.
    dark: bool,
}

impl RiggyTray {
    fn icon(&self) -> Vec<Icon> {
        let state = TrayState {
            speech: self.riggy.in_effect().speech.on,
            view: self.riggy.seen(),
        };
        self.icons.pick(state, self.dark)
    }

    /// How the speech does, and what the agent does if there is one.
    fn status(&self) -> Vec<String> {
        let speech = match self.riggy.server_state() {
            _ if self.riggy.is_asleep() => "Asleep".into(),
            ServerState::Off => "Speech is off".into(),
            ServerState::Starting => "Speech is starting…".into(),
            ServerState::Ready => format!("Speaks as {}", self.riggy.settings().speech.voice.name),
            ServerState::Failed(reason) => format!("No speech: {reason}"),
        };
        let agent = self
            .riggy
            .present()
            .map(|session| format!("{}: {}", session.name, session.state));
        std::iter::once(speech).chain(agent).collect()
    }
}

fn heading(label: String) -> MenuItem<RiggyTray> {
    StandardItem {
        // An underscore would mark the key that chooses the entry.
        label: label.replace('_', "__"),
        enabled: false,
        ..Default::default()
    }
    .into()
}

fn action(label: &str, icon: &str, activate: fn(&mut RiggyTray)) -> MenuItem<RiggyTray> {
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
        self.riggy.toggle_sleep();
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
                "Wake up",
                vec![
                    switch("With a greeting", &settings, |s| &mut s.start.with_greeting),
                    switch("With the first AI agent", &settings, |s| {
                        &mut s.start.with_agent
                    }),
                ],
            ),
            switch("Start at login", &settings, |s| &mut s.start.at_login),
        ]);
        if self.riggy.has_browser() {
            items.push(action("Agent browser", "internet-web-browser", |tray| {
                let riggy = tray.riggy.clone();
                std::thread::spawn(move || riggy.show_browser());
            }));
        }
        items.extend([
            action("Settings", "configure", |tray| {
                tray.riggy.open_settings();
            }),
            action("Quit", "application-exit", |tray| (tray.quit)()),
        ]);
        items
    }
}
