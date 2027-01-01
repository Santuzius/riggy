//! Each agent's state and the shared controls in the system tray.

mod icon;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ksni::blocking::{Handle, TrayMethods};
use ksni::menu::{CheckmarkItem, RadioGroup, RadioItem, StandardItem, SubMenu};
use ksni::{Icon, MenuItem, ToolTip};
use riggy_domain::agent::AgentSession;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::look::Rgb;
use riggy_domain::messages::Event;
use riggy_domain::ports::Desktop;
use riggy_domain::settings::{Settings, View};
use riggy_domain::speech::{Loudness, ServerState};
use riggy_services::Riggy;

use icon::{FULL, Icons, TrayState};

const VIEWS: [(&str, View); 2] = [("Off", View::Off), ("Mascot on the desktop", View::Mascot)];
/// How often the tray looks for changes to the panel and for changes without an event.
const WATCH: Duration = Duration::from_secs(2);
/// Limit pixmap updates while following the voice.
const FRAME: Duration = Duration::from_millis(100);

/// The ring while no Riggy is there.
const NOBODY: Rgb = Rgb(0x8A8F94);

/// Shows an icon for each Riggy that is there, and a neutral one while there is none.
pub fn run(riggy: &Arc<Riggy>, desktop: &dyn Desktop, quit: fn()) {
    let events = riggy.settings_joined();
    let dark = desktop.dark();
    let mut trays = Trays {
        riggy,
        quit,
        open: BTreeMap::new(),
        dark,
    };
    trays.refresh();
    let mut frame = Instant::now();
    let mut watch = frame + WATCH;
    let mut speaker = None;
    let mut levels: VecDeque<Loudness> = VecDeque::new();
    let mut level = 0.0;
    let mut brightness = FULL;
    while !trays.are_closed() {
        let now = Instant::now();
        if now >= watch {
            trays.dark = desktop.dark();
            trays.refresh();
            watch = Instant::now() + WATCH;
        }
        if speaker.is_some_and(|program| !trays.open.contains_key(&program)) {
            speaker = None;
            levels.clear();
        }
        if let Some(program) = speaker
            && now >= frame
        {
            let heard_at = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis() as u64;
            while levels.front().is_some_and(|moment| moment.at <= heard_at) {
                level = levels.pop_front().unwrap().level;
            }
            // The desktop mascots already show the voice.
            let desired = if program.is_some_and(|program| riggy.seen(program)) {
                FULL
            } else {
                icon::brightness(level)
            };
            if brightness != desired {
                trays.light(program, desired);
                brightness = desired;
            }
            frame = Instant::now() + FRAME;
        }
        let next = if speaker.is_some() {
            frame.min(watch)
        } else {
            watch
        };
        match events.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Event::Speaking {
                program, spoken, ..
            }) => {
                if let Some(previous) = speaker.take() {
                    trays.light(previous, FULL);
                }
                levels.clear();
                level = 0.0;
                brightness = FULL;
                if spoken.is_some() {
                    // A replay or a voice preview can come from an agent without a session.
                    let program = program.as_deref().map(AgentProgram::for_name);
                    speaker = trays.speaker(program);
                    frame = Instant::now();
                }
            }
            Ok(Event::Loudness { moment, .. }) if speaker.is_some() => levels.push_back(moment),
            Ok(
                Event::Settings(_)
                | Event::Shown(_)
                | Event::Figures(_)
                | Event::Asleep { .. }
                | Event::Offer(_),
            ) => {
                trays.refresh();
            }
            Err(RecvTimeoutError::Disconnected) => break,
            _ => {}
        }
    }
}

struct Trays<'a> {
    riggy: &'a Arc<Riggy>,
    quit: fn(),
    /// The one without a program is there while no Riggy is.
    open: BTreeMap<Option<AgentProgram>, Handle<RiggyTray>>,
    dark: bool,
}

impl Trays<'_> {
    fn refresh(&mut self) {
        let sessions = self.riggy.connected_sessions();
        let view = self.riggy.settings().view;
        let mut wanted: Vec<_> = self.riggy.existing().into_iter().map(Some).collect();
        if wanted.is_empty() {
            wanted.push(None);
        }
        for &program in &wanted {
            let of_program =
                |session: &&AgentSession| Some(AgentProgram::for_name(&session.name)) == program;
            // An agent that only borrows the Riggy comes after the one it belongs to.
            let is_guest = |session: &&AgentSession| AgentProgram::named(&session.name).is_none();
            let agent = sessions
                .iter()
                .filter(of_program)
                .min_by_key(is_guest)
                .cloned();
            let ring = program.map_or(NOBODY, |program| view.look_of(program).holo_color);
            if let Some(handle) = self.open.get(&program) {
                refresh(handle, self.dark, agent, ring);
            } else if let Some(handle) =
                open(self.riggy, self.quit, program, self.dark, agent, ring)
            {
                self.open.insert(program, handle);
            }
        }
        // The new ones are there first, so that there is always one.
        self.open.retain(|program, handle| {
            let is_wanted = wanted.contains(program);
            if !is_wanted {
                handle.shutdown().wait();
            }
            is_wanted
        });
    }

    fn are_closed(&self) -> bool {
        self.open.values().all(Handle::is_closed)
    }

    /// The icon that shows the voice of this agent, or of nobody.
    fn speaker(&self, program: Option<AgentProgram>) -> Option<Option<AgentProgram>> {
        let first = self.open.keys().next().copied();
        Some(program)
            .filter(|program| self.open.contains_key(program))
            .or(first)
    }

    fn light(&self, program: Option<AgentProgram>, brightness: usize) {
        if let Some(handle) = self.open.get(&program) {
            handle.update(|tray| tray.brightness = brightness);
        }
    }
}

fn refresh(handle: &Handle<RiggyTray>, dark: bool, agent: Option<AgentSession>, ring: Rgb) {
    handle.update(move |tray| {
        tray.dark = dark;
        tray.agent = agent;
        if tray.icons.ring != ring {
            tray.icons = Icons::drawn(ring);
        }
    });
}

fn open(
    riggy: &Arc<Riggy>,
    quit: fn(),
    program: Option<AgentProgram>,
    dark: bool,
    agent: Option<AgentSession>,
    ring: Rgb,
) -> Option<Handle<RiggyTray>> {
    let tray = RiggyTray {
        riggy: riggy.clone(),
        quit,
        program,
        agent,
        dark,
        icons: Icons::drawn(ring),
        brightness: FULL,
    };
    // At login Riggy may start before the panel; each icon appears with it.
    tray.assume_sni_available(true)
        .spawn()
        .inspect_err(|err| eprintln!("riggy: no tray icon: {err}"))
        .ok()
}

struct RiggyTray {
    riggy: Arc<Riggy>,
    quit: fn(),
    /// None while no Riggy is there.
    program: Option<AgentProgram>,
    agent: Option<AgentSession>,
    icons: Icons,
    brightness: usize,
    /// The icon has to be light.
    dark: bool,
}

impl RiggyTray {
    /// The Riggy that the menu and a click mean. Without agents it is the first, which comes then.
    fn meant(&self) -> AgentProgram {
        self.program.unwrap_or(AgentProgram::ClaudeCode)
    }

    fn is_asleep(&self) -> bool {
        self.program.map_or_else(
            || self.riggy.all_asleep(),
            |program| self.riggy.is_asleep(program),
        )
    }

    fn icon(&self) -> Vec<Icon> {
        let state = TrayState {
            speech: self.riggy.settings().speech.on && !self.is_asleep(),
            view: self.program.is_some_and(|program| self.riggy.seen(program)),
        };
        self.icons.pick(state, self.dark, self.brightness)
    }

    /// How the speech does, and what the agent does if there is one.
    fn status(&self) -> Vec<String> {
        let speech = match self.riggy.server_state() {
            _ if self.is_asleep() => "Asleep".into(),
            ServerState::Off => "Speech is off".into(),
            ServerState::Starting => "Speech is starting…".into(),
            ServerState::Ready => {
                let program = self
                    .agent
                    .as_ref()
                    .map_or(self.program, |agent| AgentProgram::named(&agent.name));
                format!("Speaks as {}", self.riggy.settings().voice(program).name)
            }
            ServerState::Failed(reason) => format!("No speech: {reason}"),
        };
        let agent = self.agent.as_ref().map_or_else(
            || {
                let status = self.program.map_or("No agent", |_| "Idle");
                status.into()
            },
            |session| format!("{}: {}", session.name, session.state),
        );
        vec![speech, agent]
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

fn views(shown: View) -> MenuItem<RiggyTray> {
    RadioGroup {
        selected: VIEWS
            .iter()
            .position(|(_, view)| *view == shown)
            .unwrap_or_default(),
        select: Box::new(|tray: &mut RiggyTray, chosen| {
            tray.riggy.show_for(tray.meant(), VIEWS[chosen].1)
        }),
        options: VIEWS
            .iter()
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
        match self.program {
            // The panel remembers by this name whether the user hides the icon.
            None | Some(AgentProgram::ClaudeCode) => "riggy".into(),
            Some(AgentProgram::Codex) => "riggy-codex".into(),
            Some(AgentProgram::OpenCode) => "riggy-opencode".into(),
            Some(AgentProgram::Antigravity) => "riggy-antigravity".into(),
        }
    }

    fn title(&self) -> String {
        "Riggy".into()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        self.icon()
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: self.title(),
            description: self.status().join("\n"),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        self.riggy.toggle_sleep(self.meant());
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        let settings = self.riggy.settings();
        let mut items: Vec<_> = self.status().into_iter().map(heading).collect();
        items.extend([
            MenuItem::Separator,
            switch("Speech", &settings, |s| &mut s.speech.on),
            StandardItem {
                label: "Repeat".into(),
                icon_name: "media-playlist-repeat".into(),
                enabled: self.riggy.can_repeat(self.meant()),
                activate: Box::new(|tray: &mut Self| {
                    // The user sees in the menu whether Riggy speaks.
                    let _ = tray.riggy.repeat(Some(tray.meant()));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            submenu("View", vec![views(settings.view.shown_for(self.meant()))]),
            CheckmarkItem {
                label: "Click-through".into(),
                checked: settings.view.click_through_for(self.meant()),
                activate: Box::new(|tray: &mut Self| {
                    tray.riggy.change_settings(|settings| {
                        settings.view.toggle_click_through_for(tray.meant());
                    });
                }),
                ..Default::default()
            }
            .into(),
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
