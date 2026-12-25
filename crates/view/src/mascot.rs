//! The window of the mascot: its place, its size and what the mouse does to it.

use std::time::{Duration, Instant};

use godot::classes::display_server::HandleType;
use godot::classes::window::Flags;
use godot::classes::{
    BitMap, Camera3D, DisplayServer, Engine, INode, InputEvent, InputEventMouseButton, Node3D,
    RenderingServer, Window,
};
use godot::global::{MouseButton, MouseButtonMask};
use godot::prelude::*;
use riggy_domain::messages::Request;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Surroundings};
use riggy_domain::settings::{MascotSettings, View, ViewSettings};

use crate::avatar::Travel;
use crate::flight::Flight;
use crate::habitat::Habitat;
use crate::motion::eased;
use crate::moves::Moves;
use crate::zoom::{Step, Zoom};
use crate::{placement, start};

/// Pictures per second while the user handles Riggy, while something happens, while Riggy only floats, and how often the program looks around while the screen is locked and nothing is drawn.
const HANDLED_RATE: i32 = 60;
const LIVELY_RATE: i32 = 30;
const CALM_RATE: i32 = 20;
const LOCKED_RATE: i32 = 2;

/// How far a pixel of the mouse turns Riggy, in degrees.
const TURN: f32 = 0.5;

/// How fast Riggy grows and shrinks to a new size.
const ZOOM_RATE: f32 = 12.0;
/// How far Riggy flies in one `flight_time` when it comes or leaves, in its own sizes.
const FLYING: f32 = 4.0;
/// For how many pictures Riggy waits outside for a window that does not go where it should.
const PATIENCE: u8 = 120;

/// How long the user has to leave the mascot alone until the core learns about the change.
const SETTLED: Duration = Duration::from_millis(600);

/// How long the wheel has to rest until the window gets the new size.
const WHEEL_RESTS: Duration = Duration::from_millis(250);

/// The side of the large window while it is not needed. It lies in the middle of Riggy.
const PARKED: i32 = 8;

/// How often the outline that takes clicks is adapted to Riggy's movements.
const OUTLINE_INTERVAL: Duration = Duration::from_millis(500);
/// The outline is calculated from a picture this many times smaller, and is this many of its pixels wider.
const OUTLINE_SCALE: i32 = 4;
const OUTLINE_MARGIN: i32 = 3;

/// Riggy waits outside of the desktop until its window is there and it looks to where it will fly.
#[derive(Clone, Copy)]
struct Entrance {
    outside: (i32, i32),
    to_the_right: bool,
    /// For how many pictures it has waited.
    pictures: u8,
}

/// How Riggy leaves the desktop.
#[derive(Clone, Copy)]
enum Exit {
    /// Nothing is seen of it, or there is no way out.
    AtOnce,
    /// To the side, until its middle is there.
    Through { x: f32, to_the_right: bool },
}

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
    /// Turned by the user.
    #[export]
    figure: OnEditor<Gd<Node3D>>,
    /// The middle of the space the figure moves in, as seen from its origin.
    #[export]
    middle: Vector3,
    /// How far this space reaches from there.
    #[export]
    #[init(val = 1.25)]
    reach: f32,
    /// The opening angle of the camera in the scene.
    opening: f32,
    /// The window's X11 number.
    number: Option<u32>,
    manager: Option<Box<dyn WindowManager>>,
    moves: Option<Moves>,
    surroundings: Surroundings,
    /// None until the core has told them.
    settings: Option<MascotSettings>,
    click_through: bool,
    lively: bool,
    /// Where the mouse was when it turned Riggy last. None while the user does not turn it.
    turning: Option<Vector2>,
    /// The user has changed something, the last time then.
    changed: Option<Instant>,
    /// The size Riggy has now, on its way to the one in the settings.
    size: f32,
    zoom: Zoom,
    /// The size a window has got last.
    window_size: i32,
    /// The middle of the window before its size began to change.
    anchor: (i32, i32),
    /// Riggy follows the mouse or is still on its way.
    flight: Option<Flight>,
    /// The user has begun the flight, so Riggy stays where it leads.
    by_hand: bool,
    entrance: Option<Entrance>,
    /// Riggy is not wanted any more and leaves the desktop there.
    exit: Option<Exit>,
    /// What the user had changed just before that.
    farewell: Option<MascotSettings>,
    /// The user has taken hold of Riggy while its size was still changing.
    hurries: bool,
    outlined: Option<Instant>,
    /// Riggy's outline around the middle of the window, for the size 1.
    outline: Vec<Vector2>,
}

#[godot_api]
impl INode for MascotWindow {
    fn ready(&mut self) {
        let window = DisplayServer::singleton().window_get_native_handle(HandleType::WINDOW_HANDLE);
        let manager = start::window_manager();
        // Without a display server there is no window.
        self.number = u32::try_from(window).ok().filter(|&number| number > 0);
        if let Some(window) = self.number {
            manager.keep_as_mascot(window);
            self.moves = Moves::of(window);
        }
        self.manager = Some(manager);
        let input = self.to_gd().callable("handle");
        self.large_window.connect("window_input", &input);
        self.figure.set_visible(false);
        self.opening = self.camera.get_fov();
        let distance = placement::camera_distance(self.reach, self.opening);
        let backwards = self.camera.get_basis().col_c();
        let position = self.middle + backwards * distance;
        self.camera.set_position(position);
        let view = self.camera.get_transform();
        self.large_camera.set_transform(view);
        self.set_lively(false);
    }

    fn process(&mut self, delta: f64) {
        self.watch_surroundings();
        self.change_size(delta as f32);
        self.turn();
        self.enter();
        self.fly(delta as f32);
        self.keep_moves_quiet();
        // Before the core has told the settings there is no picture, and while the screen is locked no new one.
        if self.settings.is_some()
            && !self.surroundings.locked
            && !self.click_through
            && self.zoom.rests()
            && self.flight.is_none()
            && self
                .outlined
                .is_none_or(|time| time.elapsed() > OUTLINE_INTERVAL)
        {
            self.outline();
        }
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        self.handle(event);
    }
}

#[godot_dyn]
impl Habitat for MascotWindow {
    fn suits(&self, view: View) -> bool {
        view == View::Mascot
    }

    /// Shows what is kept, unless the user is just changing it.
    fn show(&mut self, settings: &ViewSettings) {
        let (mascot, click_through) = (&settings.mascot, settings.click_through);
        if click_through != self.click_through || self.settings.is_none() {
            self.click_through = click_through;
            self.outlined = None;
            if let Some(flight) = &mut self.flight {
                flight.release();
            }
            let mut window = self.window();
            window.set_mouse_passthrough_polygon(&PackedVector2Array::new());
            window.set_flag(Flags::MOUSE_PASSTHROUGH, click_through);
            self.offer_large_window(!click_through);
        }
        if self.exit.take().is_some() {
            self.fly_home();
        }
        if !self.is_handled() && self.settings.as_ref() != Some(mascot) {
            self.settings = Some(mascot.clone());
            self.arrange();
        }
    }

    /// Leaves the desktop through its closest side. Afterwards nothing is shown any more, unless Riggy is wanted again before that.
    fn leave(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let place = match &self.flight {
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
        let outside = placement::outside(whole(from), size, screens);
        let outside = outside.filter(|_| self.figure.is_visible() && self.number.is_some());
        self.entrance = None;
        self.turning = None;
        self.by_hand = false;
        self.hurries = !self.zoom.rests();
        // Until it has turned to the side, Riggy ends what it was doing.
        if let Some(flight) = &mut self.flight {
            flight.release();
        }
        self.exit = Some(outside.map_or(Exit::AtOnce, |(x, _)| Exit::Through {
            x: x as f32,
            to_the_right: x as f32 > from.x,
        }));
    }

    /// Riggy has left the desktop.
    fn is_gone(&self) -> bool {
        match self.exit {
            None => false,
            Some(Exit::AtOnce) => true,
            Some(Exit::Through { x, to_the_right }) => {
                let middle = self
                    .flight
                    .map_or_else(|| self.middle(), |flight| flight.middle());
                if to_the_right {
                    middle.x >= x
                } else {
                    middle.x <= x
                }
            }
        }
    }

    /// Whether something happens that needs smooth pictures.
    fn set_lively(&mut self, lively: bool) {
        self.lively = lively;
        let rate = if self.surroundings.locked {
            LOCKED_RATE
        } else if self.is_handled() {
            HANDLED_RATE
        } else if lively {
            LIVELY_RATE
        } else {
            CALM_RATE
        };
        let mut engine = Engine::singleton();
        if engine.get_max_fps() != rate {
            engine.set_max_fps(rate);
        }
    }

    fn is_turned(&self) -> bool {
        self.turning.is_some()
    }

    /// How Riggy crosses the screen: it hovers unless it comes or leaves.
    fn travel(&self) -> Travel {
        let speed = match &self.flight {
            Some(flight) if self.zoom.rests() => {
                flight.speed() * Vector2::new(1.0, -1.0) / self.size
            }
            _ => Vector2::ZERO,
        };
        let flies_to_the_right = match (self.exit, self.entrance, &self.flight) {
            (Some(Exit::Through { to_the_right, .. }), ..) => Some(to_the_right),
            (_, Some(entrance), _) => Some(entrance.to_the_right),
            (.., Some(flight)) => flight.arrives_to_the_right(),
            _ => None,
        };
        match flies_to_the_right {
            Some(to_the_right) => Travel::Flying {
                speed,
                to_the_right,
            },
            None => Travel::Hovering(speed),
        }
    }

    /// Riggy looks to where it comes or leaves, so it flies there now.
    fn set_off(&mut self) {
        let Some(mascot) = &self.settings else {
            return;
        };
        let speed = FLYING * self.size / mascot.flight_time;
        let middle = self.middle();
        if let (Some(entrance), Some(home)) = (self.entrance, self.home())
            && self.is_at(entrance)
        {
            self.entrance = None;
            self.by_hand = false;
            self.figure.set_visible(true);
            self.flight = Some(Flight::arriving(middle, home, speed));
        }
        let Some(Exit::Through { to_the_right, .. }) = self.exit else {
            return;
        };
        let flight = self.flight.get_or_insert_with(|| Flight::from(middle));
        flight.leave(if to_the_right { speed } else { -speed });
    }

    /// What the user has changed, once they are done with it.
    fn request(&mut self) -> Option<Request> {
        self.change().map(Request::Mascot)
    }
}

#[godot_api]
impl MascotWindow {
    /// What the mouse does in one of the windows.
    #[func]
    fn handle(&mut self, event: Gd<InputEvent>) {
        if let Ok(button) = event.try_cast::<InputEventMouseButton>() {
            self.press(&button);
        }
    }
}

impl MascotWindow {
    fn window(&self) -> Gd<Window> {
        let window = self.base().get_window();
        window.expect("a node in the tree has a window")
    }

    /// What the user has changed, once they are done with it.
    fn change(&mut self) -> Option<MascotSettings> {
        if self.farewell.is_some() {
            return self.farewell.take();
        }
        if self.changed?.elapsed() < SETTLED || !self.zoom.rests() || self.flight.is_some() {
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
            || self.flight.is_some()
            || self.exit.is_some()
    }

    /// Gives the window its size and its place, and turns the figure.
    fn arrange(&mut self) {
        let Some(mascot) = &self.settings else {
            return;
        };
        self.figure.set_basis(direction(mascot));
        let size = mascot.size;
        self.size = size as f32;
        let Some(middle) = placement::middle(mascot, &self.surroundings.screens) else {
            return;
        };
        self.place_window(size as i32, middle);
        if !self.figure.is_visible() {
            let outside = placement::outside(middle, size as i32, &self.surroundings.screens);
            self.entrance = outside.map(|outside| Entrance {
                outside,
                to_the_right: outside.0 < middle.0,
                pictures: 0,
            });
        }
    }

    /// Keeps Riggy at the side of the desktop until it flies in.
    fn enter(&mut self) {
        let Some(entrance) = self.entrance else {
            return;
        };
        if self.moves.is_none() {
            // Without an X server there are no places.
            self.entrance = None;
            self.figure.set_visible(true);
            return;
        }
        if !self.is_at(entrance) {
            self.put_window(entrance.outside);
        }
        self.entrance = Some(Entrance {
            pictures: entrance.pictures.saturating_add(1),
            ..entrance
        });
    }

    /// Whether the window is where Riggy comes from, or will never be.
    fn is_at(&self, entrance: Entrance) -> bool {
        self.middle_of_window() == entrance.outside || entrance.pictures > PATIENCE
    }

    /// The place the settings name.
    fn home(&self) -> Option<Vector2> {
        let mascot = self.settings.as_ref()?;
        let (x, y) = placement::middle(mascot, &self.surroundings.screens)?;
        Some(Vector2::new(x as f32, y as f32))
    }

    /// Flies to the place the settings name.
    fn fly_home(&mut self) {
        if let (Some(home), Some(flight)) = (self.home(), &mut self.flight) {
            self.by_hand = false;
            flight.head_for(home);
        }
    }

    fn place_window(&mut self, size: i32, middle: (i32, i32)) {
        let area = Area::around(middle, size);
        self.window_size = size;
        if let Some(moves) = &mut self.moves {
            moves.tell(true);
        }
        self.outlined = None;
        if let (true, Some(number), Some(manager)) =
            (self.figure.is_visible(), self.number, &self.manager)
        {
            manager.place(number, area);
        } else {
            // The window manager may not know the new window yet, and nothing is seen that could jump.
            let mut window = self.window();
            window.set_size(Vector2i::new(size, size));
            window.set_position(Vector2i::new(area.x, area.y));
        }
    }

    /// Lets Godot hear about its window only until it has got its size.
    fn keep_moves_quiet(&mut self) {
        let sized = self.zoom.rests()
            && self.figure.is_visible()
            && self.window().get_size().x == self.window_size;
        if let (true, Some(moves)) = (sized, &mut self.moves) {
            moves.tell(false);
        }
    }

    fn place_large_window(&mut self, size: i32) {
        let area = Area::around(self.anchor, size);
        let window = &mut self.large_window;
        window.set_size(Vector2i::new(size, size));
        window.set_position(Vector2i::new(area.x, area.y));
    }

    fn middle_of_window(&self) -> (i32, i32) {
        // The window lags behind a flight.
        if let Some(flight) = &self.flight {
            return whole(flight.middle());
        }
        let window = self.window();
        let half = window.get_size() / 2;
        let corner = self.moves.as_ref().map(Moves::corner);
        let (x, y) = corner.unwrap_or_else(|| {
            let corner = window.get_position();
            (corner.x, corner.y)
        });
        (x + half.x, y + half.y)
    }

    /// Opens the large window, still without anything to see, or closes it. Only a mascot that takes clicks can be resized with the mouse.
    fn offer_large_window(&mut self, open: bool) {
        self.zoom = Zoom::default();
        self.show_figure();
        if self.number.is_some() {
            self.large_window.set_visible(open);
        }
    }

    /// Lets Riggy appear in those windows that show it now.
    fn show_figure(&mut self) {
        const EVERYTHING: u32 = 0xF_FFFF;
        let layers = |shown: bool| if shown { EVERYTHING } else { 0 };
        let (usual, large) = (self.zoom.usual_shows(), self.zoom.large_shows());
        self.camera.set_cull_mask(layers(usual));
        self.large_camera.set_cull_mask(layers(large));
    }

    /// Lets Riggy grow or shrink to the size the user wants, and gives the windows what they need for it.
    fn change_size(&mut self, delta: f32) {
        if self.settings.is_none() {
            return;
        }
        if !self.zoom.rests() {
            let goal = self.settings.as_ref().map_or(0.0, |kept| kept.size as f32);
            if self.zoom.is_free() {
                self.size = eased(self.size, goal, ZOOM_RATE, delta);
            }
            let rests = self.changed.is_none_or(|time| time.elapsed() > WHEEL_RESTS);
            // The hand is quicker than the animation.
            if self.hurries && self.zoom.is_free() {
                self.size = goal;
            }
            let rests = rests || self.hurries;
            let settled = rests && (self.size - goal).abs() < 0.5;
            if settled {
                self.size = goal;
            }
            let changing = if self.zoom.waits_for_large() {
                self.large_window.get_size()
            } else {
                self.window().get_size()
            };
            let sized = changing.x == self.window_size;
            let before = self.zoom;
            let step = self.zoom.next(sized, settled);
            if before != self.zoom {
                self.show_figure();
            }
            match step {
                Some(Step::PlaceUsual) => self.place_window(goal as i32, self.anchor),
                Some(Step::ParkLarge) => {
                    self.place_large_window(PARKED);
                    self.hurries = false;
                }
                Some(Step::PlaceLarge) | None => {}
            }
        }
        self.fit_cameras();
    }

    /// Shows Riggy in its size, whatever size the windows have at this moment.
    fn fit_cameras(&mut self) {
        let (opening, size) = (self.opening, self.size);
        let usual = (self.window(), &mut self.camera);
        let mut changed = false;
        for (window, camera) in [usual, (self.large_window.clone(), &mut self.large_camera)] {
            let opening = placement::widened(opening, window.get_size().x as f32, size);
            // The large window is tiny while it rests; then nobody sees it.
            if opening > 1.0 && (opening - camera.get_fov()).abs() > 1e-3 {
                camera.set_fov(opening);
                changed = true;
            }
        }
        if changed {
            self.take_clicks();
        }
    }

    fn watch_surroundings(&mut self) {
        let Some(manager) = &self.manager else {
            return;
        };
        let surroundings = manager.surroundings();
        if surroundings == self.surroundings {
            return;
        }
        if surroundings.locked != self.surroundings.locked {
            RenderingServer::singleton().set_render_loop_enabled(!surroundings.locked);
        }
        let moved = surroundings.screens != self.surroundings.screens;
        self.surroundings = surroundings;
        if moved && !self.is_handled() {
            self.arrange();
        } else if moved && !self.by_hand && self.exit.is_none() {
            self.fly_home();
        }
    }

    fn press(&mut self, event: &Gd<InputEventMouseButton>) {
        if self.exit.is_some() {
            return;
        }
        let pressed = event.is_pressed();
        // Both windows have Riggy in their middle. Where the mouse is now does not help: it may have gone on since.
        let window = if event.get_window_id() == i64::from(self.large_window.get_window_id()) {
            self.large_window.clone()
        } else {
            self.window()
        };
        let size = window.get_size();
        let point = event.get_position() - Vector2::new(size.x as f32, size.y as f32) / 2.0;
        match event.get_button_index() {
            MouseButton::LEFT if pressed => {
                self.hurries = !self.zoom.rests();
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
        let flight = self.flight.get_or_insert_with(|| Flight::from(middle));
        flight.hold(point);
        self.by_hand = true;
    }

    /// The middle of Riggy on the screens.
    fn middle(&self) -> Vector2 {
        let (x, y) = if self.zoom.rests() {
            self.middle_of_window()
        } else {
            self.anchor
        };
        Vector2::new(x as f32, y as f32)
    }

    /// Lets the window fly after the mouse. While the size changes, Riggy waits where it is.
    fn fly(&mut self, delta: f32) {
        let (Some(flight), Some(mascot), true) =
            (&mut self.flight, &self.settings, self.zoom.rests())
        else {
            return;
        };
        let pressed = is_pressed(MouseButtonMask::LEFT);
        let before = whole(flight.middle());
        flight.follow(mouse(), pressed, 4.0 / mascot.flight_time, delta);
        let middle = whole(flight.middle());
        if flight.has_arrived() {
            self.flight = None;
            self.outlined = None;
        }
        if middle != before {
            if self.by_hand {
                self.changed = Some(Instant::now());
            }
            self.put_window(middle);
        }
    }

    /// Moves the window without a change of its size.
    fn put_window(&self, middle: (i32, i32)) {
        if let (Some(number), Some(manager)) = (self.number, &self.manager) {
            manager.place(number, Area::around(middle, self.window_size));
        }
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
            const LIMIT: f32 = MascotSettings::TILT_LIMIT;
            mascot.turn = (mascot.turn + pixels.x * TURN + 180.0).rem_euclid(360.0) - 180.0;
            mascot.tilt = (mascot.tilt + pixels.y * TURN).clamp(-LIMIT, LIMIT);
            self.figure.set_basis(direction(mascot));
            self.changed = Some(Instant::now());
        }
    }

    /// Changes the size around the middle of the window.
    fn resize(&mut self, notches: f32) {
        if !self.large_window.is_visible() {
            return;
        }
        let largest = DisplayServer::singleton().screen_get_size();
        let largest = largest.x.min(largest.y);
        let Some(mascot) = &mut self.settings else {
            return;
        };
        mascot.size = placement::resized(mascot.size, notches, largest.unsigned_abs());
        self.changed = Some(Instant::now());
        if self.zoom.rests() {
            self.anchor = self.middle_of_window();
        }
        if self.zoom.begin() == Some(Step::PlaceLarge) {
            self.window_size = largest;
            self.place_large_window(largest);
        }
        self.show_figure();
    }

    /// Lets only Riggy itself take clicks, not the empty parts of the window.
    fn outline(&mut self) {
        let picture = self.base().get_viewport().and_then(|v| v.get_texture());
        let Some(mut picture) = picture.and_then(|texture| texture.get_image()) else {
            return;
        };
        self.outlined = Some(Instant::now());
        let size = picture.get_size() / OUTLINE_SCALE;
        if size.x < 1 || size.y < 1 {
            return;
        }
        picture.resize(size.x, size.y);
        let mut covered = BitMap::new_gd();
        covered.create_from_image_alpha(&picture);
        let whole = Rect2i::new(Vector2i::ZERO, size);
        covered.grow_mask(OUTLINE_MARGIN, whole);
        let shapes = covered.opaque_to_polygons(whole);
        if let Some(outline) = shapes.iter_shared().max_by_key(PackedVector2Array::len) {
            let middle = Vector2::new(size.x as f32, size.y as f32) / 2.0;
            let scale = OUTLINE_SCALE as f32 / self.size;
            let points = outline.as_slice().iter();
            self.outline = points.map(|&point| (point - middle) * scale).collect();
            self.take_clicks();
        }
    }

    /// Lets the windows take clicks where the outline lies now.
    fn take_clicks(&mut self) {
        if self.click_through || self.outline.is_empty() {
            return;
        }
        for mut window in [self.window(), self.large_window.clone()] {
            if !window.is_visible() {
                continue;
            }
            let size = window.get_size();
            let middle = Vector2::new(size.x as f32, size.y as f32) / 2.0;
            let points = self.outline.iter().map(|&point| middle + point * self.size);
            window.set_mouse_passthrough_polygon(&points.collect());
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

/// The direction in which Riggy looks at the user. Up and down is always meant as the user sees it, however far it is turned.
fn direction(mascot: &MascotSettings) -> Basis {
    let tilt = Basis::from_axis_angle(Vector3::RIGHT, mascot.tilt.to_radians());
    tilt * Basis::from_axis_angle(Vector3::UP, mascot.turn.to_radians())
}
