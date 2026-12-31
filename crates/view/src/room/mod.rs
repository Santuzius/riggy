//! The window that shows Riggy in a room: its size, and what the mouse does in it.

mod camera;
mod figure;
mod monitors;
mod ride;
mod scene;
mod settings;
mod surface;

use std::time::{Duration, Instant};

use godot::classes::display_server::CursorShape;
use godot::classes::window::{Flags, Mode};
use godot::classes::{
    Camera3D, DisplayServer, INode, InputEvent, InputEventKey, InputEventMouse,
    InputEventMouseButton, InputEventMouseMotion, Node3D, RenderingServer, ShaderMaterial, Window,
};
use godot::global::{Key, MouseButton};
use godot::prelude::*;
use riggy_domain::agent::Present;
use riggy_domain::agent_programs::AgentProgram;
use riggy_domain::messages::{Event, Request};
use riggy_domain::monitors::Content;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Scheme, Surroundings};
use riggy_domain::settings::{Change, Colours, RoomSettings, Settings, View, ViewSettings};

use self::camera::{Eye, Sight};
use self::figure::{Figure, HOME_LAYER, SECOND_LAYER};
use self::monitors::{Monitors, Shine, Style};
use self::ride::Pose;
use self::scene::{Scene, Spot};
use self::settings::SettingsPicture;
use self::surface::Surface;
use crate::avatar::{Glow, Performance, Travel};
use crate::habitat::{Habitat, LOCKED_RATE, window_number};
use crate::start;
use crate::themes::theme;

/// Pictures per second while the camera rides or the user looks around, while something happens and otherwise.
const MOVING_RATE: i32 = 60;
const LIVELY_RATE: i32 = 40;
const CALM_RATE: i32 = 30;

/// How long the user has to leave the size of the window alone until the core learns about it.
const SETTLED: Duration = Duration::from_millis(600);
/// How long after the last movement of the mouse the pictures stay smooth.
const LOOKED_AROUND: Duration = Duration::from_millis(1500);

/// How much of the way to the closest picture one notch of the wheel goes.
const NOTCH: f32 = 0.2;
/// How far Riggy reaches from its spot to all sides, with some air around it, in metres.
const REACH: f32 = 0.75;
/// Where the figures float. The room also has a console monitor for the remaining agent.
const HOME: &str = "home";
const SECOND: &str = "second";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    Home,
    Second,
}

struct Second {
    agent: AgentProgram,
    figure: Figure,
    performance: Performance,
}

#[derive(GodotClass)]
#[class(base = Node, init)]
pub struct RoomWindow {
    base: Base<Node>,
    #[export]
    camera: OnEditor<Gd<Camera3D>>,
    #[export]
    figure: OnEditor<Gd<Node3D>>,
    #[export]
    figure_scene: OnEditor<Gd<PackedScene>>,
    /// What a monitor shows of an agent's session.
    #[export]
    session_picture: OnEditor<Gd<PackedScene>>,
    /// The glass of a monitor with a picture, and of one that waits for an agent.
    #[export]
    picture: OnEditor<Gd<ShaderMaterial>>,
    #[export]
    waiting: OnEditor<Gd<ShaderMaterial>>,
    /// The glass of the monitor for the settings.
    #[export]
    gear: OnEditor<Gd<ShaderMaterial>>,
    /// The same two with light colours.
    #[export]
    light_waiting: OnEditor<Gd<ShaderMaterial>>,
    #[export]
    light_gear: OnEditor<Gd<ShaderMaterial>>,
    #[export]
    settings_panel: OnEditor<Gd<PackedScene>>,
    #[init(val = OnReady::manual())]
    eye: OnReady<Eye>,
    #[init(val = OnReady::manual())]
    riggy: OnReady<Figure>,
    second: Option<Second>,
    #[init(val = OnReady::manual())]
    manager: OnReady<Box<dyn WindowManager>>,
    /// None if the room cannot be opened.
    scene: Option<Scene>,
    monitors: Option<Monitors>,
    /// None in a room without a monitor for them.
    settings: Option<SettingsPicture>,
    /// None until the core has told them.
    shown: Option<View>,
    sizes: RoomSettings,
    /// The colours the user wants on the monitors, and those that are there.
    #[init(val = Colours::System)]
    colours: Colours,
    #[init(val = Scheme::Dark)]
    scheme: Scheme,
    /// The size the window has, and since when the user has left it alone.
    size: Vector2i,
    resized: Option<Instant>,
    /// How many agent monitors show a picture, including the first one's waiting ring.
    active_monitors: usize,
    looked_around: Option<Instant>,
    /// Which Riggy the user turns just now.
    turning: Option<Place>,
    locked: bool,
    /// The user has closed the window, and the core knows it.
    closing: bool,
    told: bool,
    gone: bool,
}

#[godot_api]
impl INode for RoomWindow {
    fn ready(&mut self) {
        self.base().get_tree().set_auto_accept_quit(false);
        let close = self.to_gd().callable("close");
        self.window().connect("close_requested", &close);
        self.manager.init(start::window_manager());
        self.eye.init(Eye::new(self.camera.clone()));
        let mut own = self.to_gd().upcast::<Node>();
        let furnished = {
            // Adding a node calls back into this one.
            let _free = self.base_mut();
            Scene::furnished(own.clone())
        };
        let light = furnished.as_ref().map_or(1.0, Scene::riggy_light);
        self.riggy
            .init(Figure::new(self.figure.clone(), light, HOME_LAYER));
        self.riggy.set_visible(false);
        match furnished {
            Ok(scene) => {
                let style = self.style();
                let (agents, settings) = (scene.agent_monitors(), scene.settings_monitor());
                let monitors = {
                    let _free = self.base_mut();
                    Monitors::new(agents, settings, style, &mut own)
                };
                if let Some(number) = monitors.settings() {
                    let size = monitors.surfaces()[number].size;
                    let panel = self.settings_panel.clone();
                    let _free = self.base_mut();
                    let picture = SettingsPicture::new(&panel, size.x / size.y, &mut own);
                    drop(_free);
                    self.settings = Some(picture);
                }
                self.monitors = Some(monitors);
                self.scene = Some(scene);
            }
            Err(err) => {
                godot_error!("{err}");
                self.gone = true;
            }
        }
    }

    fn process(&mut self, delta: f64) {
        self.watch_desktop();
        self.watch_size();
        let delta = delta as f32;
        if let Some(monitors) = &mut self.monitors {
            monitors.go_on(delta);
        }
        self.eye.go_on(delta);
        let eye = self.eye.position();
        if let Some(home) = self.spot(HOME) {
            self.riggy.go_on(home, eye, delta);
        }
        let spot = self.spot(SECOND);
        if let (Some(second), Some(spot)) = (&mut self.second, spot) {
            second.figure.go_on(spot, eye, delta);
        }
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        if self.is_for_settings(&event) {
            return;
        }
        let event = match event.try_cast::<InputEventMouseMotion>() {
            Ok(motion) => {
                self.looked_around = Some(Instant::now());
                let movement = motion.get_relative();
                return match self.turning {
                    Some(Place::Home) => self.riggy.turn_by(movement),
                    Some(Place::Second) => {
                        if let Some(second) = &mut self.second {
                            second.figure.turn_by(movement);
                        }
                    }
                    None => self.point_at(motion.get_position()),
                };
            }
            Err(event) => event,
        };
        let event = match event.try_cast::<InputEventMouseButton>() {
            Ok(button) => return self.press(&button),
            Err(event) => event,
        };
        if let Ok(key) = event.try_cast::<InputEventKey>()
            && key.is_pressed()
            && key.get_keycode() == Key::ESCAPE
        {
            // First back from a monitor, then back to the whole room.
            self.zoom(-1.0);
            self.look_at(Sight::Room);
        }
    }
}

#[godot_api]
impl RoomWindow {
    /// The user has closed the window. It stays until the core has agreed.
    #[func]
    fn close(&mut self) {
        self.closing = true;
    }
}

#[godot_dyn]
impl Habitat for RoomWindow {
    fn suits(&self, view: View) -> bool {
        view.is_room()
    }

    fn show(&mut self, settings: &ViewSettings) {
        if self.gone && self.scene.is_some() {
            self.gone = false;
            self.closing = false;
            self.told = false;
        }
        self.colours = settings.colors;
        if self.shown == Some(settings.shown) && self.sizes == settings.room {
            return;
        }
        let is_new = self.shown != Some(settings.shown);
        self.shown = Some(settings.shown);
        self.sizes = settings.room;
        self.fit_window();
        if is_new {
            let overview = self.overview();
            self.eye.open(overview);
        }
    }

    /// The window closes at once; a room is not something that flies away.
    fn leave(&mut self) {
        self.gone = true;
    }

    fn is_gone(&self) -> bool {
        self.gone
    }

    fn frame_rate(&self, lively: bool) -> i32 {
        let moves = self.eye.is_riding()
            || self
                .looked_around
                .is_some_and(|time| time.elapsed() < LOOKED_AROUND)
            || self.monitors.as_ref().is_some_and(Monitors::is_changing);
        if self.locked {
            LOCKED_RATE
        } else if moves {
            MOVING_RATE
        } else if lively {
            LIVELY_RATE
        } else {
            CALM_RATE
        }
    }

    fn is_turned(&self) -> bool {
        self.turning == Some(Place::Home)
    }

    fn travel(&self) -> Travel {
        let camera = self.eye.rotation();
        camera.map_or_else(Travel::default, |camera| self.riggy.travel(camera))
    }

    fn brightness(&self) -> f32 {
        self.riggy.brightness()
    }

    fn set_off(&mut self) {}

    fn requests(&mut self) -> Vec<Request> {
        let mut requests = Vec::new();
        if let Some(settings) = &mut self.settings {
            requests = settings.panel().bind_mut().requests();
        }
        if self.closing && !self.told {
            self.told = true;
            requests.push(Request::Sleep);
        }
        let size = self.new_size().map(Change::Room);
        requests.extend(size.map(Request::Change));
        requests
    }

    fn hear(&mut self, event: &Event) {
        if let Event::Settings(settings) = event {
            self.paint(|monitors, painter| monitors.dress(&settings.view, painter));
        }
        if let Some(settings) = &mut self.settings {
            settings.panel().bind_mut().hear(event);
        }
        if *event == Event::OpenSettings
            && let Some(number) = self.monitors.as_ref().and_then(Monitors::settings)
        {
            if let Some(window) = window_number() {
                self.manager.bring_forward(window);
            }
            self.look_at(Sight::Monitor(number));
        }
    }

    fn fill_monitors(&mut self, contents: &[Content]) {
        self.paint(|monitors, painter| monitors.fill(contents, painter));
        if let Sight::Monitor(number) = self.eye.sight()
            && let Some(monitors) = &self.monitors
            && !monitors.is_on(number)
        {
            self.look_at(Sight::Room);
        }
        let monitors = contents.len().max(1);
        if monitors != self.active_monitors {
            self.active_monitors = monitors;
            self.head_for_sight();
        }
    }

    fn light_up(&mut self, glow: Glow) {
        self.riggy.light_up(glow);
    }
}

impl RoomWindow {
    pub fn show_home(&mut self, shown: bool) {
        self.riggy.set_visible(shown);
        if !shown && self.turning == Some(Place::Home) {
            self.turning = None;
        }
    }

    /// The program that has a second figure, if the room has a spot for it.
    pub fn show_second(
        &mut self,
        next: Option<AgentProgram>,
        present: Option<&Present>,
    ) -> Option<AgentProgram> {
        let previous = self.second.as_ref().map(|second| second.agent);
        if previous != next {
            if let Some(second) = self.second.take() {
                second.figure.remove();
                if self.turning == Some(Place::Second) {
                    self.turning = None;
                }
            }
            if let (Some(agent), Some(spot)) = (next, self.spot(SECOND)) {
                let strength = self.scene.as_ref().map_or(1.0, Scene::riggy_light);
                let root = self.figure_scene.instantiate_as::<Node3D>();
                {
                    let mut parent = self.to_gd().upcast::<Node>();
                    let _free = self.base_mut();
                    parent.add_child(&root);
                }
                let mut figure = Figure::new(root, strength, SECOND_LAYER);
                figure.go_on(spot, self.eye.position(), 0.0);
                let performance = figure.performance();
                self.second = Some(Second {
                    agent,
                    figure,
                    performance,
                });
            }
            self.head_for_sight();
        }
        let second = self.second.as_mut()?;
        second.performance.present(present);
        Some(second.agent)
    }

    pub fn dress_second(&mut self, settings: &Settings, still: bool) {
        if let Some(second) = &mut self.second {
            second
                .performance
                .dress(settings.view.look_of(second.agent), still);
        }
    }

    pub fn hear_second(&mut self, agent: AgentProgram, event: &Event) {
        if let Some(second) = &mut self.second
            && second.agent == agent
        {
            second.performance.hear(event);
        }
    }

    pub fn speak_as(&mut self, agent: AgentProgram, on: bool) {
        if let Some(second) = &mut self.second
            && second.agent == agent
        {
            second.performance.speak(on);
        }
    }

    pub fn advance_second(&mut self, now: u64, still: bool) -> i32 {
        let Some(second) = &mut self.second else {
            return 0;
        };
        let travel = self
            .eye
            .rotation()
            .map_or_else(Travel::default, |camera| second.figure.travel(camera));
        let glow = second.performance.advance(
            now,
            still || self.turning == Some(Place::Second),
            travel,
            None,
            second.figure.brightness(),
        );
        second.figure.light_up(glow);
        let lively = second.performance.is_lively();
        self.frame_rate(lively)
    }

    /// How large the user has made the window, once they are done with it.
    fn new_size(&mut self) -> Option<RoomSettings> {
        if self.resized?.elapsed() < SETTLED {
            return None;
        }
        self.resized = None;
        match self.window().get_mode() {
            Mode::WINDOWED => {
                self.sizes = RoomSettings {
                    width: self.size.x.cast_unsigned(),
                    height: self.size.y.cast_unsigned(),
                    maximised: false,
                };
            }
            // It keeps the size it goes back to.
            Mode::MAXIMIZED => self.sizes.maximised = true,
            _ => return None,
        }
        Some(self.sizes)
    }

    /// Hands the event to the settings if the user is at their monitor and means them.
    fn is_for_settings(&mut self, event: &Gd<InputEvent>) -> bool {
        let Some(number) = self.monitors.as_ref().and_then(Monitors::settings) else {
            return false;
        };
        let surface = self.surfaces()[number];
        let Some(settings) = self.settings.as_mut().filter(|settings| settings.is_open()) else {
            return false;
        };
        if let Ok(key) = event.clone().try_cast::<InputEventKey>() {
            if key.get_keycode() != Key::ESCAPE {
                settings.type_in(event);
                return true;
            }
            // First back from a list or a palette, then from the monitor.
            return key.is_pressed() && settings.close_popups();
        }
        let Ok(mouse) = event.clone().try_cast::<InputEventMouse>() else {
            return false;
        };
        let (from, along) = self.eye.ray(mouse.get_position());
        let Some(at) = surface.point(from, along) else {
            return false;
        };
        let is_press = event
            .clone()
            .try_cast::<InputEventMouseButton>()
            .is_ok_and(|button| button.is_pressed());
        // A slider may be drawn beyond the edge, but a click beside the monitor leads away from it.
        if is_press && surface.distance(from, along).is_none() {
            return false;
        }
        settings.point(&mouse, at);
        self.looked_around = Some(Instant::now());
        true
    }

    /// The settings are on their monitor while the user looks at it.
    fn open_or_close_settings(&mut self) {
        let height = self.size.y;
        let (Some(settings), Some(monitors)) = (&mut self.settings, &mut self.monitors) else {
            return;
        };
        let is_wanted = monitors
            .settings()
            .is_some_and(|number| self.eye.sight() == Sight::Monitor(number));
        if is_wanted {
            if settings.is_open() {
                settings.fit(height);
            } else {
                monitors.show_settings(Some(settings.open(height)));
            }
        } else if settings.is_open() {
            settings.close();
            monitors.show_settings(None);
        }
    }

    /// Gives the monitors something to show.
    fn paint(&mut self, change: impl FnOnce(&mut Monitors, &mut Gd<Node>)) {
        let mut painter = self.to_gd().upcast::<Node>();
        if let Some(mut monitors) = self.monitors.take() {
            {
                // Adding a node calls back into this one.
                let _free = self.base_mut();
                change(&mut monitors, &mut painter);
            }
            self.monitors = Some(monitors);
        }
    }

    fn window(&self) -> Gd<Window> {
        let window = self.base().get_window();
        window.expect("a node in the tree has a window")
    }

    /// Makes the window an ordinary one, as large as the user has left it and the screen allows.
    fn fit_window(&mut self) {
        let mut window = self.window();
        // Before the first picture it was the invisible window of the mascot.
        window.set_title("Riggy");
        window.set_transparent_background(false);
        window.set_flag(Flags::TRANSPARENT, false);
        window.set_flag(Flags::BORDERLESS, false);
        let free = DisplayServer::singleton().screen_get_usable_rect();
        let RoomSettings { width, height, .. } = self.sizes;
        let mut size = Vector2i::new(width.cast_signed(), height.cast_signed());
        if free.size.x > 0 && free.size.y > 0 {
            size = size.coord_min(free.size);
        }
        let smallest = RoomSettings::SIDES.0.cast_signed();
        window.set_min_size(Vector2i::new(smallest, smallest));
        if window.get_size() != size {
            window.set_size(size);
            window.move_to_center();
        }
        if self.sizes.maximised {
            window.set_mode(Mode::MAXIMIZED);
        }
        self.size = size;
        self.resized = None;
    }

    /// Notices that the user resizes the window.
    fn watch_size(&mut self) {
        let size = self.window().get_size();
        if self.shown.is_some() && size != self.size {
            self.size = size;
            self.resized = Some(Instant::now());
            // What the camera has to hold depends on the format of the window.
            self.head_for_sight();
            self.open_or_close_settings();
        }
    }

    fn watch_desktop(&mut self) {
        let Surroundings { locked, scheme, .. } = self.manager.surroundings();
        if locked != self.locked {
            self.locked = locked;
            RenderingServer::singleton().set_render_loop_enabled(!locked);
        }
        let scheme = self.colours.scheme(scheme);
        if scheme != self.scheme {
            self.scheme = scheme;
            self.recolour();
        }
    }

    /// How the monitors look in the present colours.
    fn style(&self) -> Style {
        let (waiting, gear, shine) = match self.scheme {
            Scheme::Dark => (&self.waiting, &self.gear, Shine::DARK),
            Scheme::Light => (&self.light_waiting, &self.light_gear, Shine::LIGHT),
        };
        Style {
            session: self.session_picture.clone(),
            picture: self.picture.clone(),
            waiting: (*waiting).clone(),
            gear: (*gear).clone(),
            theme: theme(self.scheme),
            shine,
        }
    }

    /// Gives the monitors and the settings the present colours.
    fn recolour(&mut self) {
        let style = self.style();
        self.paint(|monitors, painter| monitors.restyle(style, painter));
        if let Some(settings) = &mut self.settings {
            settings.panel().bind_mut().wear(self.scheme);
            if let (true, Some(monitors)) = (settings.is_open(), &mut self.monitors) {
                monitors.show_settings(Some(settings.picture()));
            }
        }
    }

    /// Width divided by height.
    fn format(&self) -> f32 {
        self.size.x.max(1) as f32 / self.size.y.max(1) as f32
    }

    fn overview(&self) -> Option<Pose> {
        self.scene.as_ref()?.overview(self.format())
    }

    fn spot(&self, name: &str) -> Option<Spot> {
        self.scene.as_ref()?.spot(name, self.format())
    }

    fn surfaces(&self) -> Vec<Surface> {
        let monitors = self.monitors.as_ref();
        monitors.map(Monitors::surfaces).unwrap_or_default()
    }

    /// Where the camera belongs now.
    fn goal(&self) -> Option<Pose> {
        let overview = self.overview()?;
        let format = self.format();
        Some(match self.eye.sight() {
            Sight::Room => {
                let closest = overview.close_to(&self.places(), format);
                overview.towards(closest, self.eye.closeness())
            }
            Sight::Monitor(number) => {
                let surfaces = self.surfaces();
                surfaces.get(number)?.view(overview.opening, format)
            }
        })
    }

    /// The outlines of what the closest picture holds: the monitors of the agents and the Riggies next to them. Without an agent it is the same as with one.
    fn places(&self) -> Vec<Vector3> {
        let monitors = self.monitors.iter().flat_map(Monitors::agent_surfaces);
        let monitors = monitors
            .take(self.active_monitors.max(1))
            .flat_map(|surface| surface.corners());
        let spots = [Some(HOME), self.second.as_ref().map(|_| SECOND)];
        let riggies = spots
            .into_iter()
            .flatten()
            .filter_map(|name| self.spot(name))
            .flat_map(|spot| {
                [Vector3::LEFT, Vector3::RIGHT, Vector3::UP, Vector3::DOWN]
                    .map(|side| spot.place + side * REACH)
            });
        monitors.chain(riggies).collect()
    }

    fn head_for_sight(&mut self) {
        if let Some(goal) = self.goal() {
            self.eye.head_for(goal);
        }
    }

    fn look_at(&mut self, sight: Sight) {
        if self.eye.look_at(sight) {
            self.head_for_sight();
            self.open_or_close_settings();
        }
    }

    fn zoom(&mut self, part: f32) {
        if self.eye.zoom(part) {
            self.head_for_sight();
        }
    }

    fn press(&mut self, button: &Gd<InputEventMouseButton>) {
        let pressed = button.is_pressed();
        match button.get_button_index() {
            MouseButton::LEFT if pressed => {
                let monitor = self.monitor_at(button.get_position());
                // A click into the monitor the user looks at is meant for what it shows.
                self.look_at(monitor.map_or(Sight::Room, Sight::Monitor));
            }
            MouseButton::RIGHT => {
                let (from, along) = self.eye.ray(button.get_position());
                self.turning = if pressed {
                    let home = self
                        .riggy
                        .hit(from, along)
                        .map(|distance| (distance, Place::Home));
                    let second = self.second.as_ref().and_then(|second| {
                        second
                            .figure
                            .hit(from, along)
                            .map(|distance| (distance, Place::Second))
                    });
                    home.into_iter()
                        .chain(second)
                        .min_by(|(a, _), (b, _)| a.total_cmp(b))
                        .map(|(_, place)| place)
                } else {
                    None
                };
            }
            MouseButton::WHEEL_UP if pressed => self.zoom(NOTCH),
            MouseButton::WHEEL_DOWN if pressed => self.zoom(-NOTCH),
            _ => {}
        }
    }

    /// The monitor there, if it has something to show.
    fn monitor_at(&self, point: Vector2) -> Option<usize> {
        let (from, along) = self.eye.ray(point);
        self.monitors.as_ref()?.hit(from, along)
    }

    /// Follows the mouse a little, and shows that monitors can be clicked.
    fn point_at(&mut self, point: Vector2) {
        let half = self.window().get_size();
        let half = Vector2::new(half.x as f32, half.y as f32) / 2.0;
        let from_middle = (point - half) / half;
        self.eye.follow(Vector2::new(
            from_middle.x.clamp(-1.0, 1.0),
            (-from_middle.y).clamp(-1.0, 1.0),
        ));
        let clickable = self.eye.sight() == Sight::Room && self.monitor_at(point).is_some();
        let shape = if clickable {
            CursorShape::POINTING_HAND
        } else {
            CursorShape::ARROW
        };
        let mut display = DisplayServer::singleton();
        if display.cursor_get_shape() != shape {
            display.cursor_set_shape(shape);
        }
    }
}
