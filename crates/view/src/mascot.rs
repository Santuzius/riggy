//! The window of the mascot: its place, its size and what the mouse does to it.

use std::time::{Duration, Instant};

use godot::classes::display_server::HandleType;
use godot::classes::window::Flags;
use godot::classes::{
    BitMap, Camera3D, DisplayServer, Engine, INode, InputEvent, InputEventMouseButton,
    InputEventMouseMotion, Node3D, RenderingServer, Window,
};
use godot::global::MouseButton;
use godot::prelude::*;
use riggy_domain::ports::WindowManager;
use riggy_domain::screens::Surroundings;
use riggy_domain::settings::MascotSettings;

use crate::{placement, start};

/// Pictures per second while something happens, while Riggy only floats, and how often the program looks around while the screen is locked and nothing is drawn.
const LIVELY_RATE: i32 = 30;
const CALM_RATE: i32 = 20;
const LOCKED_RATE: i32 = 2;

/// How far a pixel of the mouse turns Riggy, in degrees.
const TURN: f32 = 0.5;

/// How long the user has to leave the mascot alone until the core learns about the change.
const SETTLED: Duration = Duration::from_millis(600);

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
    manager: Option<Box<dyn WindowManager>>,
    surroundings: Surroundings,
    /// None until the core has told them.
    settings: Option<MascotSettings>,
    click_through: bool,
    lively: bool,
    turning: bool,
    /// The user has changed something, the last time then.
    changed: Option<Instant>,
    /// Where the window was seen last; a difference means that the user moves it.
    position: Vector2i,
    /// The user has pressed the button that moves the window.
    moving: bool,
    outlined: Option<Instant>,
}

#[godot_api]
impl INode for MascotWindow {
    fn ready(&mut self) {
        let window = DisplayServer::singleton().window_get_native_handle(HandleType::WINDOW_HANDLE);
        let manager = start::window_manager();
        // Without a display server there is no window.
        if let Ok(window @ 1..) = u32::try_from(window) {
            manager.keep_as_mascot(window);
        }
        self.manager = Some(manager);
        self.figure.set_visible(false);
        let distance = placement::camera_distance(self.reach, self.camera.get_fov());
        let backwards = self.camera.get_basis().col_c();
        let position = self.middle + backwards * distance;
        self.camera.set_position(position);
        self.set_lively(false);
    }

    fn process(&mut self, _delta: f64) {
        self.watch_surroundings();
        self.watch_position();
        // Before the core has told the settings there is no picture, and while the screen is locked no new one.
        if self.settings.is_some()
            && !self.surroundings.locked
            && !self.click_through
            && self
                .outlined
                .is_none_or(|time| time.elapsed() > OUTLINE_INTERVAL)
        {
            self.outline();
        }
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        match event.try_cast::<InputEventMouseButton>() {
            Ok(button) => self.press(&button),
            Err(event) => {
                if let Ok(motion) = event.try_cast::<InputEventMouseMotion>()
                    && self.turning
                {
                    self.turn(motion.get_relative().x);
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
        }
        if self.changed.is_none() && self.settings.as_ref() != Some(mascot) {
            self.settings = Some(mascot.clone());
            self.arrange();
        }
    }

    /// What the user has changed, once they are done with it.
    pub fn change(&mut self) -> Option<MascotSettings> {
        if self.changed?.elapsed() < SETTLED {
            return None;
        }
        self.changed = None;
        self.moving = false;
        let window = self.window();
        let middle = window.get_position() + window.get_size() / 2;
        let mascot = self.settings.as_mut()?;
        placement::remember(mascot, (middle.x, middle.y), &self.surroundings.screens);
        Some(mascot.clone())
    }

    /// Whether something happens that needs smooth pictures.
    pub fn set_lively(&mut self, lively: bool) {
        self.lively = lively;
        let handled = self.changed.is_some() || self.turning;
        let rate = if self.surroundings.locked {
            LOCKED_RATE
        } else if lively || handled {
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
        self.figure
            .set_rotation_degrees(Vector3::new(0.0, mascot.turn, 0.0));
        let Some((x, y)) = placement::middle(mascot, &self.surroundings.screens) else {
            return;
        };
        self.place_window(mascot.size as i32, Vector2i::new(x, y));
        self.figure.set_visible(true);
    }

    fn place_window(&mut self, size: i32, middle: Vector2i) {
        self.position = middle - Vector2i::new(size, size) / 2;
        let mut window = self.window();
        window.set_size(Vector2i::new(size, size));
        window.set_position(self.position);
        self.outlined = None;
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
        let pressed = event.is_pressed();
        match event.get_button_index() {
            MouseButton::LEFT if pressed => {
                let mut window = self.window();
                self.position = window.get_position();
                self.moving = true;
                window.start_drag();
            }
            MouseButton::RIGHT => self.turning = pressed,
            MouseButton::WHEEL_UP if pressed => self.resize(1.0),
            MouseButton::WHEEL_DOWN if pressed => self.resize(-1.0),
            _ => {}
        }
    }

    fn turn(&mut self, pixels: f32) {
        if let Some(mascot) = &mut self.settings {
            mascot.turn = (mascot.turn + pixels * TURN + 180.0).rem_euclid(360.0) - 180.0;
            self.figure
                .set_rotation_degrees(Vector3::new(0.0, mascot.turn, 0.0));
            self.changed = Some(Instant::now());
        }
    }

    /// Changes the size around the middle of the window.
    fn resize(&mut self, notches: f32) {
        let window = self.window();
        let Some(mascot) = &mut self.settings else {
            return;
        };
        let largest = DisplayServer::singleton().screen_get_size();
        let largest = largest.x.min(largest.y).unsigned_abs();
        let middle = window.get_position() + window.get_size() / 2;
        mascot.size = placement::resized(mascot.size, notches, largest);
        let size = mascot.size as i32;
        self.place_window(size, middle);
        self.changed = Some(Instant::now());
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
        if let Some(mut outline) = shapes.iter_shared().max_by_key(PackedVector2Array::len) {
            for point in outline.as_mut_slice() {
                *point *= OUTLINE_SCALE as f32;
            }
            self.window().set_mouse_passthrough_polygon(&outline);
        }
    }
}
