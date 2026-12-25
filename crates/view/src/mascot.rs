//! The window of the mascot: its place, its size and what the mouse does to it.

use std::time::{Duration, Instant};

use godot::classes::display_server::HandleType;
use godot::classes::window::Flags;
use godot::classes::{
    BitMap, Camera3D, DisplayServer, Engine, INode, Input, InputEvent, InputEventMouseButton,
    InputEventMouseMotion, Node3D, RenderingServer, Window,
};
use godot::global::MouseButton;
use godot::prelude::*;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::{Area, Surroundings};
use riggy_domain::settings::MascotSettings;

use crate::motion::eased;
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
    surroundings: Surroundings,
    /// None until the core has told them.
    settings: Option<MascotSettings>,
    click_through: bool,
    lively: bool,
    turning: bool,
    /// The user has changed something, the last time then.
    changed: Option<Instant>,
    /// The size Riggy has now, on its way to the one in the settings.
    size: f32,
    zoom: Zoom,
    /// The size a window has got last.
    window_size: i32,
    /// The middle of the window before its size began to change.
    anchor: (i32, i32),
    /// Where the window was seen last; a difference means that the user moves it.
    position: Vector2i,
    /// The user has pressed the button that moves the window.
    moving: bool,
    /// Where the mouse was when the user pressed it while the size was still changing.
    wants_to_move: Option<Vector2i>,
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
        self.watch_position();
        self.change_size(delta as f32);
        // Before the core has told the settings there is no picture, and while the screen is locked no new one.
        if self.settings.is_some()
            && !self.surroundings.locked
            && !self.click_through
            && self.zoom.rests()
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

#[godot_api]
impl MascotWindow {
    /// What the mouse does in one of the windows.
    #[func]
    fn handle(&mut self, event: Gd<InputEvent>) {
        match event.try_cast::<InputEventMouseButton>() {
            Ok(button) => self.press(&button),
            Err(event) => {
                if let Ok(motion) = event.try_cast::<InputEventMouseMotion>()
                    && self.turning
                {
                    self.turn(motion.get_relative());
                }
            }
        }
    }
}

impl MascotWindow {
    fn window(&self) -> Gd<Window> {
        let window = self.base().get_window();
        window.expect("a node in the tree has a window")
    }

    /// Shows what is kept, unless the user is just changing it.
    pub fn show(&mut self, mascot: &MascotSettings, click_through: bool) {
        if click_through != self.click_through || self.settings.is_none() {
            self.click_through = click_through;
            self.outlined = None;
            let mut window = self.window();
            window.set_mouse_passthrough_polygon(&PackedVector2Array::new());
            window.set_flag(Flags::MOUSE_PASSTHROUGH, click_through);
            self.offer_large_window(!click_through);
        }
        if self.changed.is_none() && self.settings.as_ref() != Some(mascot) {
            self.settings = Some(mascot.clone());
            self.arrange();
        }
    }

    /// What the user has changed, once they are done with it.
    pub fn change(&mut self) -> Option<MascotSettings> {
        if self.changed?.elapsed() < SETTLED || !self.zoom.rests() {
            return None;
        }
        self.changed = None;
        self.moving = false;
        let middle = self.middle_of_window();
        let mascot = self.settings.as_mut()?;
        placement::remember(mascot, middle, &self.surroundings.screens);
        Some(mascot.clone())
    }

    /// Whether something happens that needs smooth pictures.
    pub fn set_lively(&mut self, lively: bool) {
        self.lively = lively;
        let handled = self.changed.is_some() || self.turning;
        let rate = if self.surroundings.locked {
            LOCKED_RATE
        } else if handled {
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
        self.figure.set_visible(true);
    }

    fn place_window(&mut self, size: i32, middle: (i32, i32)) {
        let area = Area::around(middle, size);
        self.window_size = size;
        self.position = Vector2i::new(area.x, area.y);
        self.outlined = None;
        if let (true, Some(number), Some(manager)) =
            (self.figure.is_visible(), self.number, &self.manager)
        {
            manager.place(number, area);
        } else {
            // The window manager may not know the new window yet, and nothing is seen that could jump.
            let mut window = self.window();
            window.set_size(Vector2i::new(size, size));
            window.set_position(self.position);
        }
    }

    fn place_large_window(&mut self, size: i32) {
        let area = Area::around(self.anchor, size);
        let window = &mut self.large_window;
        window.set_size(Vector2i::new(size, size));
        window.set_position(Vector2i::new(area.x, area.y));
    }

    fn middle_of_window(&self) -> (i32, i32) {
        let window = self.window();
        let middle = window.get_position() + window.get_size() / 2;
        (middle.x, middle.y)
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
            if self.wants_to_move.is_some() && self.zoom.is_free() {
                self.size = goal;
            }
            let rests = rests || self.wants_to_move.is_some();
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
                Some(Step::ParkLarge) => self.park_large_window(),
                Some(Step::PlaceLarge) | None => {}
            }
        }
        self.fit_cameras();
    }

    fn park_large_window(&mut self) {
        self.place_large_window(PARKED);
        let pressed = Input::singleton().is_mouse_button_pressed(MouseButton::LEFT);
        if let (Some(start), true) = (self.wants_to_move.take(), pressed) {
            // The hand has gone on meanwhile.
            let way = DisplayServer::singleton().mouse_get_position() - start;
            let middle = (self.anchor.0 + way.x, self.anchor.1 + way.y);
            self.place_window(self.window_size, middle);
            self.move_window();
        }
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

    /// Follows the user's hand, whatever Riggy does by itself.
    pub fn is_turning(&self) -> bool {
        self.turning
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
        if moved && self.changed.is_none() {
            self.arrange();
        }
    }

    /// The window manager moves the window for the user, and tells only where it is.
    fn watch_position(&mut self) {
        if !self.moving {
            return;
        }
        let position = self.window().get_position();
        if position != self.position {
            self.position = position;
            self.changed = Some(Instant::now());
        }
    }

    fn press(&mut self, event: &Gd<InputEventMouseButton>) {
        godot_print!(
            "press {:?} {}",
            event.get_button_index(),
            event.is_pressed()
        );
        let pressed = event.is_pressed();
        match event.get_button_index() {
            MouseButton::LEFT if pressed => {
                if self.zoom.rests() {
                    self.move_window();
                } else {
                    self.wants_to_move = Some(DisplayServer::singleton().mouse_get_position());
                }
            }
            MouseButton::RIGHT => self.turning = pressed,
            MouseButton::WHEEL_UP if pressed => self.resize(1.0),
            MouseButton::WHEEL_DOWN if pressed => self.resize(-1.0),
            _ => {}
        }
    }

    /// Lets the window follow the mouse until the button is released.
    fn move_window(&mut self) {
        let mut window = self.window();
        self.position = window.get_position();
        self.moving = true;
        window.start_drag();
    }

    fn turn(&mut self, pixels: Vector2) {
        if let Some(mascot) = &mut self.settings {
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

/// The direction in which Riggy looks at the user. Up and down is always meant as the user sees it, however far it is turned.
fn direction(mascot: &MascotSettings) -> Basis {
    let tilt = Basis::from_axis_angle(Vector3::RIGHT, mascot.tilt.to_radians());
    tilt * Basis::from_axis_angle(Vector3::UP, mascot.turn.to_radians())
}
