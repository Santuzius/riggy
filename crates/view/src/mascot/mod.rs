//! The window of the mascot: its place, its size and what the mouse does to it.

mod attention;
mod bubble;
mod carrier;
mod flight;
mod handling;
mod moves;
mod outline;
mod passage;
mod placement;
mod surroundings;
mod travelling;
mod windows;
mod zoom;

use std::sync::Arc;
use std::time::{Duration, Instant};

use godot::classes::{Camera3D, INode, InputEvent, InputEventMouseButton, Node3D, Window};
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{Event, Request};
use riggy_domain::ports::{DesktopLight, Pointer, WindowManager};
use riggy_domain::screens::{Area, Surroundings};
use riggy_domain::settings::{
    Bubbles, Change, Colours, MascotPlace, MascotSettings, Settings, SpeechSettings,
};
use riggy_domain::speech::{ServerState, Spoken};

use self::attention::Attention;
use self::bubble::{Bubble, GREETS, SAID};
use self::carrier::Carrier;
use self::flight::Flight;
use self::outline::Outline;
use self::passage::{Entrance, Exit};
use self::windows::{Sight, Windows};
use crate::avatar::Studio;
use crate::motion::Turn;
use crate::start;

/// Pictures per second while the user handles Riggy, while something happens and while Riggy only floats.
const HANDLED_RATE: i32 = 60;
const LIVELY_RATE: i32 = 30;
const CALM_RATE: i32 = 20;
/// How often the program looks around while the screen is locked and nothing is drawn.
const LOCKED_RATE: i32 = 2;
/// How long the user has to leave the mascot alone until the core learns about the change.
const SETTLED: Duration = Duration::from_millis(600);

#[derive(GodotClass)]
#[class(base = Node, init)]
pub struct MascotWindow {
    base: Base<Node>,
    /// Looks from the direction it has in the scene, from as far as needed to see everything.
    #[export]
    camera: OnEditor<Gd<Camera3D>>,
    /// The window that shows Riggy while its size changes, and its camera. Godot opens windows that cannot get the focus past the window manager, so it appears without an animation and in no list of windows.
    #[export]
    large_window: OnEditor<Gd<Window>>,
    #[export]
    large_camera: OnEditor<Gd<Camera3D>>,
    /// The lights on Riggy.
    #[export]
    studio: OnEditor<Gd<Studio>>,
    /// Turned by the user.
    #[export]
    figure: OnEditor<Gd<Node3D>>,
    /// Shows what an agent has said.
    #[export]
    bubble: OnEditor<Gd<Bubble>>,
    /// The middle of the space the figure moves in, as seen from its origin.
    #[export]
    middle: Vector3,
    /// How far this space reaches from there.
    #[export]
    #[init(val = 1.25)]
    reach: f32,
    #[init(val = OnReady::manual())]
    windows: OnReady<Windows>,
    #[init(val = OnReady::manual())]
    desktop: OnReady<Box<dyn DesktopLight>>,
    /// The part of the desktop that shines on Riggy now.
    lit_from: Option<Area>,
    #[init(val = OnReady::manual())]
    pointer: OnReady<Box<dyn Pointer>>,
    /// Where the pointer matters: near Riggy and on its bubble.
    noticed_in: Option<Area>,
    attention: Attention,
    /// What Riggy looks at, to its right and up as the user sees it, in its own sizes.
    noticed: Option<Vector2>,
    surroundings: Surroundings,
    /// None until the core has told them.
    settings: Option<MascotSettings>,
    /// Its own part of them, which the user changes by hand.
    place: MascotPlace,
    /// Where it stands instead while it greets the user in the setup.
    scene: Option<MascotPlace>,
    /// The agent it belongs to.
    #[init(val = AgentProgram::HOST)]
    agent: AgentProgram,
    /// The places of the mascots before it when it first appeared or its own place was reset.
    beside: Vec<MascotPlace>,
    /// The message that the agent has sent last.
    message: Option<u64>,
    speech: SpeechSettings,
    #[init(val = ServerState::Off)]
    server: ServerState,
    click_through: bool,
    #[init(val = Colours::System)]
    colours: Colours,
    /// Where the mouse was when it turned Riggy last. None while the user does not turn it.
    turning: Option<Vector2>,
    /// The user has changed something, the last time then.
    changed: Option<Instant>,
    /// The size Riggy has now, on its way to the one in the settings.
    size: f32,
    /// Moves the window while Riggy follows the mouse or is still on its way.
    #[init(val = OnReady::manual())]
    carrier: OnReady<Carrier>,
    /// The user has begun the flight, so Riggy stays where it leads.
    by_hand: bool,
    entrance: Option<Entrance>,
    /// Riggy is not wanted any more and leaves the desktop there.
    exit: Option<Exit>,
    /// What the user had changed just before that.
    farewell: Option<MascotPlace>,
    /// The user has taken hold of Riggy while its size was still changing.
    hurries: bool,
    outline: Outline,
}

#[godot_api]
impl INode for MascotWindow {
    fn ready(&mut self) {
        let usual = Sight {
            window: self
                .base()
                .get_window()
                .expect("a node in the tree has a window"),
            camera: self.camera.clone(),
        };
        let large = Sight {
            window: self.large_window.clone(),
            camera: self.large_camera.clone(),
        };
        let manager: Arc<dyn WindowManager> = start::window_manager().into();
        self.carrier.init(Carrier::new(manager.clone()));
        self.windows
            .init(Windows::new(usual, large, manager, self.middle, self.reach));
        self.desktop.init(start::desktop_light());
        self.pointer.init(start::pointer());
        let input = self.to_gd().callable("handle");
        self.large_window.connect("window_input", &input);
        self.figure.set_visible(false);
    }

    fn process(&mut self, delta: f64) {
        self.watch_surroundings();
        self.change_size(delta as f32);
        self.turn();
        self.enter();
        self.fly();
        self.take_light(delta as f32);
        self.look_around(delta as f32);
        self.show_bubble(delta as f32);
        if self.figure.is_visible() {
            self.windows.keep_moves_quiet();
        }
        // Before the core has told the settings there is no picture, and while the screen is locked no new one.
        if self.settings.is_some()
            && !self.surroundings.locked
            && !self.click_through
            && self.windows.rest()
            && !self.carrier.flies()
            && self.outline.is_due()
        {
            self.adapt_outline();
        }
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        self.handle(event);
    }
}

impl MascotWindow {
    /// Shows what is kept, unless the user is just changing it.
    pub(crate) fn show(&mut self, settings: &Settings) {
        let used = &settings.agents.used;
        let settings = &settings.view;
        let place = self.scene.clone();
        let place = place.unwrap_or_else(|| settings.place_of(self.agent));
        let is_sent_home = place.places.is_empty() && !self.place.places.is_empty();
        if self.settings.is_none() || is_sent_home {
            let before = AgentProgram::ALL
                .into_iter()
                .take_while(|&it| it != self.agent)
                .filter(|other| used.contains(other));
            self.beside = before.map(|other| settings.place_of(other)).collect();
        }
        let click_through = settings.click_through_for(self.agent);
        if click_through != self.click_through || self.settings.is_none() {
            self.click_through = click_through;
            self.outline.forget();
            self.carrier.change(Flight::release);
            self.windows.let_clicks_through(click_through);
            self.bubble.bind_mut().let_close(!click_through);
        }
        self.colours = settings.colors;
        self.colour_bubble();
        let mascot = &settings.mascot;
        self.switch_bubbles(mascot.bubbles);
        let letters = mascot.bubble_text as i32;
        self.bubble.bind_mut().write_in(letters);
        if self.exit.take().is_some() {
            self.fly_home();
        }
        if !self.is_handled() && (self.settings.as_ref() != Some(mascot) || self.place != place) {
            self.settings = Some(mascot.clone());
            self.place = place;
            self.arrange();
        }
    }

    /// Whether something happens that needs smooth pictures.
    pub(crate) fn frame_rate(&self, lively: bool) -> i32 {
        if self.surroundings.locked {
            LOCKED_RATE
        } else if self.is_handled() {
            HANDLED_RATE
        } else if lively {
            LIVELY_RATE
        } else {
            CALM_RATE
        }
    }

    pub(crate) fn is_turned(&self) -> bool {
        self.turning.is_some()
    }

    pub(crate) fn hear(&mut self, event: &Event) {
        match event {
            Event::Settings(settings) => self.speech = settings.speech.clone(),
            Event::Scene(scene) => self.scene = scene.get(&self.agent).cloned(),
            Event::Offer(offer) if offer.server != self.server => {
                self.server = offer.server.clone();
                if let Some(mascot) = &self.settings {
                    self.switch_bubbles(mascot.bubbles);
                }
            }
            _ => {}
        }
        let mut bubble = self.bubble.bind_mut();
        // Several texts may wait for the voice, and some come from no agent.
        if let Event::Speaking {
            program,
            spoken: Some(spoken),
            already_playing: false,
        } = event
        {
            let speaker = program
                .as_deref()
                .and_then(|name| speaker(self.agent, name));
            bubble.say(spoken.clone(), speaker, SAID);
        }
    }

    pub(crate) fn present(&mut self, present: Option<&Present>) {
        let mut bubble = self.bubble.bind_mut();
        bubble.take_note(present.and_then(|present| present.note.as_ref()));
        // The agent's work can go on without a new message.
        let message = present.map(|present| present.message);
        let is_new = std::mem::replace(&mut self.message, message) != message;
        if let Some(present) = present.filter(|present| !present.known) {
            if !is_new {
                return;
            }
            bubble.say(
                Spoken {
                    agent: Some(present.session.id),
                    text: present.session.text.clone(),
                },
                speaker(self.agent, &present.session.name),
                if self.scene.is_some() { GREETS } else { SAID },
            );
        } else {
            bubble.fall_silent();
        }
    }

    pub(crate) fn tint_bubble(&mut self, colour: Color) {
        self.bubble.bind_mut().take_over(colour);
    }

    /// What the user has changed, once they are done with it, and the bubble they have closed.
    pub(crate) fn requests(&mut self) -> Vec<Request> {
        let agent = self.agent;
        let place = self.change().map(|place| {
            Request::Change(Change::AgentPlace {
                agent,
                place: Some(place),
            })
        });
        let closed = self.bubble.bind_mut().closed().map(Request::Dismiss);
        place.into_iter().chain(closed).collect()
    }
}

/// The name that the bubble has to tell: that of an agent which borrows the Riggy of another one.
fn speaker(owner: AgentProgram, name: &str) -> Option<&str> {
    (AgentProgram::named(name) != Some(owner)).then_some(name)
}

#[godot_api]
impl MascotWindow {
    pub fn belong_to(&mut self, agent: AgentProgram) {
        self.agent = agent;
    }

    /// What the mouse does in one of the windows.
    #[func]
    fn handle(&mut self, event: Gd<InputEvent>) {
        if let Ok(button) = event.try_cast::<InputEventMouseButton>() {
            self.press(&button);
        }
    }
}

impl MascotWindow {
    /// What the user has changed, once they are done with it.
    fn change(&mut self) -> Option<MascotPlace> {
        if self.scene.is_some() {
            // It is there for the moment only.
            self.changed = None;
            self.farewell = None;
        }
        if self.farewell.is_some() {
            return self.farewell.take();
        }
        if self.changed?.elapsed() < SETTLED || !self.windows.rest() || self.carrier.flies() {
            return None;
        }
        self.changed = None;
        let middle = self.middle_of_window();
        placement::remember(&mut self.place, middle, &self.surroundings.screens);
        Some(self.place.clone())
    }

    /// Gives the window its size and its place, and turns the figure.
    fn arrange(&mut self) {
        self.figure.set_basis(Turn::of(&self.place).basis());
        let size = self.place.size;
        self.size = size as f32;
        let Some(middle) = self.home_pixel() else {
            return;
        };
        let seen = self.figure.is_visible();
        self.windows.place(size as i32, middle, seen);
        self.outline.forget();
        if !seen {
            self.entrance = Entrance::to(middle, size as i32, &self.surroundings.screens);
        }
    }

    fn colour_bubble(&mut self) {
        let scheme = self.colours.scheme(self.surroundings.scheme);
        self.bubble.bind_mut().wear(scheme);
    }

    fn switch_bubbles(&mut self, bubbles: Bubbles) {
        let has_voice = self.speech.have_voice(&self.server);
        let are_shown = self.scene.is_some() || bubbles.are_shown(has_voice);
        let on = are_shown && self.windows.exist();
        self.bubble.bind_mut().switch(on);
    }

    /// Keeps the bubble at Riggy.
    fn show_bubble(&mut self, delta: f32) {
        let seen = self.figure.is_visible() && self.exit.is_none();
        let riggy = seen.then(|| (self.middle(), self.size));
        let screens = &self.surroundings.screens;
        self.bubble.bind_mut().go_on(riggy, screens, delta);
    }
}
