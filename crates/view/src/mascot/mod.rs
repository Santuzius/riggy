//! The window of the mascot: its place, its size and what the mouse does to it.

mod attention;
mod bubble;
mod carrier;
mod flight;
mod moves;
mod outline;
mod passage;
mod placement;
mod windows;
mod zoom;

use std::sync::Arc;
use std::time::{Duration, Instant};

use godot::classes::{
    Camera3D, DisplayServer, INode, InputEvent, InputEventMouseButton, Node3D, RenderingServer,
    Window,
};
use godot::global::{MouseButton, MouseButtonMask};
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{Event, Request};
use riggy_domain::ports::{DesktopLight, Pointer, WindowManager};
use riggy_domain::screens::{Area, Scheme, Surroundings};
use riggy_domain::settings::{
    Bubbles, Change, Colours, MascotPlace, MascotSettings, SpeechSettings, ViewSettings,
};
use riggy_domain::speech::{ServerState, Spoken};

use self::attention::Attention;
use self::bubble::Bubble;
use self::carrier::{Carrier, Course};
use self::flight::Flight;
use self::outline::Outline;
use self::passage::{Entrance, Exit};
use self::windows::{Sight, Windows};
use self::zoom::Step;
use crate::avatar::{Noticed, Studio, Travel};
use crate::motion::{Turn, eased};
use crate::start;

/// Pictures per second while the user handles Riggy, while something happens and while Riggy only floats.
const HANDLED_RATE: i32 = 60;
const LIVELY_RATE: i32 = 30;
const CALM_RATE: i32 = 20;
/// How often the program looks around while the screen is locked and nothing is drawn.
const LOCKED_RATE: i32 = 2;

/// How fast Riggy grows and shrinks to a new size.
const ZOOM_RATE: f32 = 12.0;
/// How far Riggy flies in one `flight_time` when it comes or leaves, in its own sizes.
const FLYING: f32 = 4.0;

/// How far the desktop shines on Riggy: the side of the square around it that counts, in its own sizes.
const SHINING: f32 = 1.8;

/// How long the user has to leave the mascot alone until the core learns about the change.
const SETTLED: Duration = Duration::from_millis(600);

/// How long the wheel has to rest until the window gets the new size.
const WHEEL_RESTS: Duration = Duration::from_millis(250);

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
    /// The agent it belongs to; none for the first mascot.
    agent: Option<AgentProgram>,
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
    farewell: Option<MascotSettings>,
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
    pub(crate) fn show(&mut self, settings: &ViewSettings) {
        let shared = &settings.mascot;
        let own;
        let mascot = if let Some(agent) = self.agent {
            let place = settings.place_of(agent);
            let reset = place.places.is_empty()
                && self
                    .settings
                    .as_ref()
                    .is_some_and(|kept| !kept.places.is_empty());
            if self.beside.is_empty() || reset {
                let before = AgentProgram::ALL.into_iter().take_while(|&it| it != agent);
                self.beside = before
                    .map(|other| {
                        if other.is_first() {
                            MascotPlace::of(shared)
                        } else {
                            settings.place_of(other)
                        }
                    })
                    .collect();
            }
            own = place.put_on(shared.clone());
            &own
        } else {
            shared
        };
        let click_through =
            settings.click_through_for(self.agent.unwrap_or(AgentProgram::ClaudeCode));
        if click_through != self.click_through || self.settings.is_none() {
            self.click_through = click_through;
            self.outline.forget();
            self.carrier.change(Flight::release);
            self.windows.let_clicks_through(click_through);
            self.bubble.bind_mut().let_close(!click_through);
        }
        self.colours = settings.colors;
        self.colour_bubble();
        self.switch_bubbles(mascot.bubbles);
        let letters = mascot.bubble_text as i32;
        self.bubble.bind_mut().write_in(letters);
        if self.exit.take().is_some() {
            self.fly_home();
        }
        if !self.is_handled() && self.settings.as_ref() != Some(mascot) {
            self.settings = Some(mascot.clone());
            self.arrange();
        }
    }

    /// Leaves the desktop through its closest side. Afterwards nothing is shown any more, unless Riggy is wanted again before that.
    pub(crate) fn leave(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let place = match self.carrier.flight() {
            Some(flight) if self.by_hand => flight.goal(),
            _ => self.middle(),
        };
        let screens = &self.surroundings.screens;
        if self.changed.take().is_some()
            && let Some(mascot) = &mut self.settings
        {
            placement::remember(mascot, whole(place), screens);
            self.farewell = Some(mascot.clone());
        }
        let size = self.settings.as_ref().map_or(0, |kept| kept.size as i32);
        let from = self.middle();
        let exit = if self.figure.is_visible() && self.windows.exist() {
            Exit::from(whole(from), size, screens)
        } else {
            Exit::AtOnce
        };
        self.entrance = None;
        self.turning = None;
        self.by_hand = false;
        self.hurries = !self.windows.rest();
        // Until it has turned to the side, Riggy ends what it was doing.
        self.carrier.change(Flight::release);
        self.exit = Some(exit);
    }

    pub(crate) fn is_gone(&self) -> bool {
        let flight = || self.carrier.flight().map(|flight| flight.middle());
        let middle = || flight().unwrap_or_else(|| self.middle());
        self.exit.is_some_and(|exit| exit.is_passed(middle().x))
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

    /// How Riggy crosses the screen: it hovers unless it comes or leaves.
    pub(crate) fn travel(&self) -> Travel {
        let flight = self.carrier.flight();
        let speed = match flight {
            Some(flight) if self.windows.rest() => {
                flight.speed() * Vector2::new(1.0, -1.0) / self.size
            }
            _ => Vector2::ZERO,
        };
        let flies_to_the_right = match (self.exit, self.entrance, flight) {
            (Some(Exit::Through { to_the_right, .. }), ..) => Some(to_the_right),
            (_, Some(entrance), _) => Some(entrance.to_the_right),
            (.., Some(flight)) => flight.arrives_to_the_right(),
            _ => None,
        };
        match flies_to_the_right {
            Some(to_the_right) => Travel::Flying {
                speed,
                to_the_right,
                leaves: self.exit.is_some(),
            },
            None => Travel::Hovering(speed),
        }
    }

    pub(crate) fn noticed(&self) -> Option<Noticed> {
        let speed = self.settings.as_ref()?.pointer_speed;
        self.noticed.map(|place| Noticed { place, speed })
    }

    pub(crate) fn brightness(&self) -> f32 {
        self.studio.bind().brightness()
    }

    /// Riggy looks to where it comes or leaves, so it flies there now.
    pub(crate) fn set_off(&mut self) {
        let Some(mascot) = &self.settings else {
            return;
        };
        let speed = FLYING * self.size / mascot.flight_time;
        let middle = self.middle();
        if let (Some(entrance), Some(home)) = (self.entrance, self.home())
            && entrance.is_reached(self.middle_of_window())
        {
            self.entrance = None;
            self.by_hand = false;
            self.figure.set_visible(true);
            self.carrier.start(Flight::arriving(middle, home, speed));
        }
        let Some(Exit::Through { to_the_right, .. }) = self.exit else {
            return;
        };
        let speed = if to_the_right { speed } else { -speed };
        self.carrier
            .change_or_start(middle, |flight| flight.leave(speed));
    }

    pub(crate) fn hear(&mut self, event: &Event) {
        match event {
            Event::Settings(settings) => self.speech = settings.speech.clone(),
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
            bubble.say(spoken.clone(), speaker);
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
        let mascot = self.change().map(|mascot| {
            Request::Change(match self.agent {
                Some(agent) => Change::AgentPlace {
                    agent,
                    place: Some(MascotPlace::of(&mascot)),
                },
                None => Change::Mascot(mascot),
            })
        });
        let closed = self.bubble.bind_mut().closed().map(Request::Dismiss);
        mascot.into_iter().chain(closed).collect()
    }
}

/// The name that the bubble has to tell: that of an agent which borrows the Riggy of another one. `owner` is none for the first Riggy.
fn speaker(owner: Option<AgentProgram>, name: &str) -> Option<&str> {
    let owner = owner.unwrap_or(AgentProgram::ClaudeCode);
    (AgentProgram::named(name) != Some(owner)).then_some(name)
}

#[godot_api]
impl MascotWindow {
    pub fn belong_to(&mut self, agent: AgentProgram) {
        self.agent = Some(agent);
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
    fn change(&mut self) -> Option<MascotSettings> {
        if self.farewell.is_some() {
            return self.farewell.take();
        }
        if self.changed?.elapsed() < SETTLED || !self.windows.rest() || self.carrier.flies() {
            return None;
        }
        self.changed = None;
        let middle = self.middle_of_window();
        let mascot = self.settings.as_mut()?;
        placement::remember(mascot, middle, &self.surroundings.screens);
        Some(mascot.clone())
    }

    /// The user moves, turns or resizes Riggy, or has just done so.
    fn is_handled(&self) -> bool {
        self.changed.is_some()
            || self.turning.is_some()
            || self.carrier.flies()
            || self.exit.is_some()
    }

    /// Gives the window its size and its place, and turns the figure.
    fn arrange(&mut self) {
        let Some(mascot) = &self.settings else {
            return;
        };
        self.figure.set_basis(Turn::of(mascot).basis());
        let size = mascot.size;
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

    /// Keeps Riggy at the side of the desktop until it flies in.
    fn enter(&mut self) {
        let Some(mut entrance) = self.entrance.take() else {
            return;
        };
        if !self.windows.have_places() {
            self.figure.set_visible(true);
            return;
        }
        if !entrance.is_reached(self.middle_of_window()) {
            self.windows.shift(entrance.outside);
        }
        entrance.wait();
        self.entrance = Some(entrance);
    }

    /// The place the settings name.
    fn home(&self) -> Option<Vector2> {
        let (x, y) = self.home_pixel()?;
        Some(Vector2::new(x as f32, y as f32))
    }

    fn home_pixel(&self) -> Option<(i32, i32)> {
        let mascot = self.settings.as_ref()?;
        let screens = &self.surroundings.screens;
        placement::beside(mascot, &self.beside, screens)
    }

    /// Flies to the place the settings name.
    fn fly_home(&mut self) {
        if let (Some(home), true) = (self.home(), self.carrier.flies()) {
            self.by_hand = false;
            self.carrier.change(|flight| flight.head_for(home));
        }
    }

    fn middle_of_window(&self) -> (i32, i32) {
        // The window lags behind a flight.
        let flight = self.carrier.flight();
        let flight = flight.map(|flight| whole(flight.middle()));
        flight.unwrap_or_else(|| self.windows.middle())
    }

    /// Lets Riggy grow or shrink to the size the user wants, and gives the windows what they need for it.
    fn change_size(&mut self, delta: f32) {
        let Some(mascot) = &self.settings else {
            return;
        };
        let goal = mascot.size as f32;
        if !self.windows.rest() {
            if self.windows.are_free() {
                // The hand is quicker than the animation.
                self.size = if self.hurries {
                    goal
                } else {
                    eased(self.size, goal, ZOOM_RATE, delta)
                };
            }
            let rests = self.changed.is_none_or(|time| time.elapsed() > WHEEL_RESTS);
            let settled = (rests || self.hurries) && (self.size - goal).abs() < 0.5;
            if settled {
                self.size = goal;
            }
            let seen = self.figure.is_visible();
            match self.windows.go_on_resizing(settled, goal as i32, seen) {
                Some(Step::PlaceUsual) => self.outline.forget(),
                Some(Step::ParkLarge) => self.hurries = false,
                Some(Step::PlaceLarge) | None => {}
            }
        }
        if self.windows.fit_cameras(self.size) {
            self.take_clicks();
        }
    }

    fn watch_surroundings(&mut self) {
        let surroundings = self.windows.surroundings();
        if surroundings == self.surroundings {
            return;
        }
        if surroundings.locked != self.surroundings.locked {
            RenderingServer::singleton().set_render_loop_enabled(!surroundings.locked);
        }
        let moved = surroundings.screens != self.surroundings.screens;
        self.surroundings = surroundings;
        self.colour_bubble();
        if moved && !self.is_handled() {
            self.arrange();
        } else if moved && !self.by_hand && self.exit.is_none() {
            self.fly_home();
        }
    }

    /// Lets the desktop shine on Riggy, if the user wants that.
    fn take_light(&mut self, delta: f32) {
        let is_wanted = self
            .settings
            .as_ref()
            .is_some_and(|kept| kept.desktop_light)
            && self.figure.is_visible()
            && !self.surroundings.locked;
        let area = is_wanted.then(|| {
            let side = (self.size * SHINING) as i32;
            Area::around(whole(self.middle()), side)
        });
        if area != self.lit_from {
            self.lit_from = area;
            self.desktop.watch(area);
        }
        let light = area.and_then(|_| self.desktop.light());
        // A desktop that does not say what colours it has is taken for a light one.
        let scheme = self.surroundings.scheme.unwrap_or(Scheme::Light);
        self.studio.bind_mut().go_on(scheme, light, delta);
    }

    /// Looks where the mouse pointer is, if the user wants that, unless it is on the bubble, which stays then. Only a Riggy that stays where it is does, so the area seldom changes.
    fn look_around(&mut self, delta: f32) {
        let settings = self.settings.as_ref();
        let near = settings.map_or(0.0, |kept| kept.pointer_distance);
        let looks = settings.is_some_and(|kept| kept.look_at_pointer);
        let stays = self.figure.is_visible()
            && self.windows.rest()
            && self.entrance.is_none()
            && !self.is_handled()
            && !self.surroundings.locked;
        let middle = self.middle();
        let around = (stays && looks).then(|| {
            let side = (self.size * 2.0 * near) as i32;
            Area::around(whole(middle), side)
        });
        let bubble = self.bubble.bind().area().filter(|_| stays);
        let area = match (around, bubble) {
            (Some(around), Some(bubble)) => Some(around.joined_with(bubble)),
            (around, bubble) => around.or(bubble),
        };
        if area != self.noticed_in {
            self.noticed_in = area;
            self.pointer.watch(area);
        }
        let mut place = self.pointer.place();
        if let (Some(at), Some(bubble)) = (place, bubble)
            && bubble.closest(at) == at
        {
            self.bubble.bind_mut().hold();
            place = None;
        }
        let place = place.filter(|_| looks);
        self.noticed = self.attention.after(place, middle, self.size, near, delta);
    }

    fn colour_bubble(&mut self) {
        let scheme = self.colours.scheme(self.surroundings.scheme);
        self.bubble.bind_mut().wear(scheme);
    }

    fn switch_bubbles(&mut self, bubbles: Bubbles) {
        let are_shown = bubbles.are_shown(self.speech.have_voice(&self.server));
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

    fn press(&mut self, event: &Gd<InputEventMouseButton>) {
        if self.exit.is_some() {
            return;
        }
        let pressed = event.is_pressed();
        let point = self.windows.point_from_middle(event);
        match event.get_button_index() {
            MouseButton::LEFT if pressed => {
                self.hurries = !self.windows.rest();
                self.hold(point);
            }
            MouseButton::RIGHT if pressed => self.turning = Some(self.middle() + point),
            MouseButton::WHEEL_UP if pressed => self.resize(1.0),
            MouseButton::WHEEL_DOWN if pressed => self.resize(-1.0),
            _ => {}
        }
    }

    /// Riggy follows the mouse until the user lets go.
    fn hold(&mut self, point: Vector2) {
        let middle = self.middle();
        self.carrier
            .change_or_start(middle, |flight| flight.hold(point));
        self.by_hand = true;
    }

    /// The middle of Riggy on the screens.
    fn middle(&self) -> Vector2 {
        let (x, y) = if self.windows.rest() {
            self.middle_of_window()
        } else {
            self.windows.anchor()
        };
        Vector2::new(x as f32, y as f32)
    }

    /// Tells the window how to fly after the mouse. While the size changes, Riggy waits where it is.
    fn fly(&mut self) {
        let (Some(flight), Some(mascot)) = (self.carrier.flight(), &self.settings) else {
            return;
        };
        if flight.has_arrived() {
            self.carrier.land();
            self.outline.forget();
            return;
        }
        if self.by_hand && flight.speed() != Vector2::ZERO {
            self.changed = Some(Instant::now());
        }
        let course = Course {
            mouse: mouse(),
            pressed: is_pressed(MouseButtonMask::LEFT),
            rate: 4.0 / mascot.flight_time,
            window: self.windows.to_carry(),
        };
        self.carrier.steer(self.windows.rest().then_some(course));
    }

    /// Turns Riggy with the mouse. What Godot tells about the way of the mouse is not used: it depends on the window the mouse is over, and on where it was seen last.
    fn turn(&mut self) {
        let Some(before) = self.turning else {
            return;
        };
        let pressed = is_pressed(MouseButtonMask::RIGHT);
        let now = mouse();
        self.turning = pressed.then_some(now);
        let pixels = now - before;
        if pixels != Vector2::ZERO
            && let Some(mascot) = &mut self.settings
        {
            let turn = Turn::of(mascot).by(pixels);
            (mascot.turn, mascot.tilt) = (turn.side, turn.tilt);
            self.figure.set_basis(turn.basis());
            self.changed = Some(Instant::now());
        }
    }

    /// Changes the size around the middle of the window.
    fn resize(&mut self, notches: f32) {
        if !self.windows.can_resize() {
            return;
        }
        let largest = DisplayServer::singleton().screen_get_size();
        let largest = largest.x.min(largest.y);
        let Some(mascot) = &mut self.settings else {
            return;
        };
        mascot.size = placement::resized(mascot.size, notches, largest.unsigned_abs());
        self.changed = Some(Instant::now());
        let middle = self.middle_of_window();
        self.windows.begin_resizing(middle, largest);
    }

    /// Lets only Riggy itself take clicks, not the empty parts of the window.
    fn adapt_outline(&mut self) {
        let picture = self.base().get_viewport().and_then(|v| v.get_texture());
        if let Some(picture) = picture.and_then(|texture| texture.get_image()) {
            self.outline.take(picture, self.size);
            self.take_clicks();
        }
    }

    /// Lets the windows take clicks where the outline lies now.
    fn take_clicks(&mut self) {
        let outline = self.outline.points();
        if !self.click_through && !outline.is_empty() {
            self.windows.take_clicks(outline, self.size);
        }
    }
}

/// Where the mouse is on the screens.
fn mouse() -> Vector2 {
    let place = DisplayServer::singleton().mouse_get_position();
    Vector2::new(place.x as f32, place.y as f32)
}

/// Whether the button is pressed at this moment, even if nobody has told Godot that it was released.
fn is_pressed(button: MouseButtonMask) -> bool {
    let pressed = DisplayServer::singleton().mouse_get_button_state();
    pressed.is_set(button)
}

/// The closest pixel.
fn whole(point: Vector2) -> (i32, i32) {
    (point.x.round() as i32, point.y.round() as i32)
}
