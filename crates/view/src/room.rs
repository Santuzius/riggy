//! The window that shows Riggy in a room: its format, its camera and what the mouse does in it.

use std::time::{Duration, Instant};

use godot::classes::display_server::{CursorShape, HandleType};
use godot::classes::window::{Flags, Mode};
use godot::classes::{
    Camera3D, Decal, DisplayServer, Engine, INode, InputEvent, InputEventKey,
    InputEventMouseButton, InputEventMouseMotion, LightmapGi, Node3D, OmniLight3D, ProjectSettings,
    RenderingServer, ShaderMaterial, VisualInstance3D, Window,
};
use godot::global::{Key, MouseButton};
use godot::prelude::*;
use riggy_domain::messages::Request;
use riggy_domain::monitors::Content;
use riggy_domain::ports::WindowManager;
use riggy_domain::settings::{RoomSettings, View, ViewSettings};

use crate::avatar::{Glow, Travel};
use crate::habitat::Habitat;
use crate::monitors::Monitors;
use crate::motion::{Glide, Turn, eased};
use crate::ride::{Pose, Ride, Surface, first_hit};
use crate::start;

/// Pictures per second while the camera rides or the user looks around, while something happens and otherwise.
const MOVING_RATE: i32 = 60;
const LIVELY_RATE: i32 = 40;
const CALM_RATE: i32 = 30;
/// How often the program looks around while the screen is locked and nothing is drawn.
const LOCKED_RATE: i32 = 2;

/// How long the user has to leave the size of the window alone until the core learns about it.
const SETTLED: Duration = Duration::from_millis(600);
/// How long Godot has to give the window its own hints after a change, before the format is added to them.
const HINTS_WRITTEN: Duration = Duration::from_millis(300);
/// How long after the last movement of the mouse the pictures stay smooth.
const LOOKED_AROUND: Duration = Duration::from_millis(1500);

/// How far the camera moves to the side and up with the mouse, in metres, and how fast it follows.
const PARALLAX: Vector2 = Vector2::new(0.16, 0.08);
const PARALLAX_RATE: f32 = 3.0;

/// How fast Riggy floats to another spot.
const FLOAT_RATE: f32 = 2.5;

/// How much of the way to the closest picture one notch of the wheel goes.
const NOTCH: f32 = 0.2;
/// How far Riggy reaches from its spot to all sides, with some air around it, in metres.
const REACH: f32 = 0.75;
/// The most agents that have places of their own in the room, and where the Riggies of the first ones float. The third one appears on its monitor.
const PLACES: usize = 3;
const FLOATING: [(&str, &str); 2] = [("home", "home_tall"), ("second", "second")];

/// Riggy is on a layer of its own: the lamps of a room that are meant for it leave the baked walls alone, and its own light does not shine on itself.
const RIGGY_LAYER: u32 = 2;

/// The largest part of the screen a window takes by itself.
const SCREEN_PART: f32 = 0.9;

/// What the user looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sight {
    Room,
    Monitor(usize),
}

#[derive(GodotClass)]
#[class(base = Node, init)]
pub struct RoomWindow {
    base: Base<Node>,
    #[export]
    camera: OnEditor<Gd<Camera3D>>,
    #[export]
    figure: OnEditor<Gd<Node3D>>,
    /// The light that Riggy's hologram casts on the room, as bright as it is in the scene for the usual hologram.
    #[export]
    hologram_light: OnEditor<Gd<OmniLight3D>>,
    /// Falls straight down from Riggy.
    #[export]
    shadow: OnEditor<Gd<Decal>>,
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
    room: Option<Gd<Node3D>>,
    monitors: Option<Monitors>,
    surfaces: Vec<Surface>,
    manager: Option<Box<dyn WindowManager>>,
    /// The window's X11 number.
    number: Option<u32>,
    /// None until the core has told them.
    shown: Option<View>,
    sizes: RoomSettings,
    /// The size the program has given the window, the size it has now, and since when the user has left it alone.
    given: Vector2i,
    size: Vector2i,
    resized: Option<Instant>,
    /// Since when the window has a new size from the program but not yet its fixed format.
    fitted: Option<Instant>,
    #[init(val = Sight::Room)]
    sight: Sight,
    ride: Option<Ride>,
    /// How far the user has zoomed in, from 0 for the whole room to 1 for the closest picture.
    closeness: f32,
    /// How many agents have a place in the room.
    agents: usize,
    /// Where the mouse is, from -1 to 1 to the right and up, and how far the camera has followed it.
    mouse: Vector2,
    aside: Vector2,
    looked_around: Option<Instant>,
    /// Where Riggy floats.
    spot: Option<[Glide; 3]>,
    /// Where Riggy looks by itself, how the user has turned it away from there, and whether the user turns it just now.
    facing: Option<Quaternion>,
    turn: Turn,
    is_turned: bool,
    hologram_energy: f32,
    glow: Glow,
    lively: bool,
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
        self.hologram_energy = self
            .hologram_light
            .get_param(godot::classes::light_3d::Param::ENERGY);
        put_on_layer(&self.figure.clone().upcast(), RIGGY_LAYER);
        match furnished_room() {
            Ok(room) => {
                self.base_mut().add_child(&room);
                if let Some(light) = room.try_get_node_as::<LightmapGi>("Light") {
                    // It has no size of its own, so Godot would drop it as soon as the origin of the room is out of sight.
                    RenderingServer::singleton()
                        .instance_set_ignore_culling(light.get_instance(), true);
                }
                let screens = room.get_node_as::<Node>("Monitors");
                let mut monitors = Monitors::below(
                    &screens,
                    self.session_picture.clone(),
                    self.picture.clone(),
                    self.waiting.clone(),
                );
                let settings = room.try_get_node_as::<Node>("Settings");
                if let Some(mesh) = settings.and_then(|node| node.get_child(0)) {
                    monitors.add_settings(mesh.cast(), &self.gear);
                }
                self.surfaces = monitors.surfaces();
                self.monitors = Some(monitors);
                self.room = Some(room);
            }
            Err(err) => {
                godot_error!("{err}");
                self.gone = true;
            }
        }
        let window = DisplayServer::singleton().window_get_native_handle(HandleType::WINDOW_HANDLE);
        self.number = u32::try_from(window).ok().filter(|&number| number > 0);
        self.manager = Some(start::window_manager());
    }

    fn process(&mut self, delta: f64) {
        self.watch_screen_lock();
        self.watch_size();
        self.keep_format();
        let delta = delta as f32;
        if let Some(monitors) = &mut self.monitors {
            monitors.go_on(delta);
        }
        self.move_camera(delta);
        self.move_figure(delta);
    }

    fn input(&mut self, event: Gd<InputEvent>) {
        let event = match event.try_cast::<InputEventMouseMotion>() {
            Ok(motion) => {
                if self.is_turned {
                    self.turn = self.turn.by(motion.get_relative());
                    self.looked_around = Some(Instant::now());
                    return;
                }
                return self.point_at(motion.get_position());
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
            if self.sight == Sight::Room {
                self.zoom(-1.0);
            }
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
        self.closing = false;
        self.told = false;
        if self.shown == Some(settings.shown) && self.sizes == settings.room {
            return;
        }
        let is_new = self.shown != Some(settings.shown);
        self.shown = Some(settings.shown);
        self.sizes = settings.room;
        self.fit_window();
        if is_new {
            self.sight = Sight::Room;
            self.closeness = 0.0;
            self.ride = self.goal().map(Ride::at);
        }
    }

    /// The window closes at once; a room is not something that flies away.
    fn leave(&mut self) {
        self.gone = true;
    }

    fn is_gone(&self) -> bool {
        self.gone
    }

    fn set_lively(&mut self, lively: bool) {
        self.lively = lively;
        let moves = self.ride.is_some_and(|ride| !ride.rests())
            || self
                .looked_around
                .is_some_and(|time| time.elapsed() < LOOKED_AROUND)
            || self.monitors.as_ref().is_some_and(Monitors::is_changing);
        let rate = if self.locked {
            LOCKED_RATE
        } else if moves {
            MOVING_RATE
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
        self.is_turned
    }

    fn travel(&self) -> Travel {
        let (Some(spot), Some(ride)) = (&self.spot, &self.ride) else {
            return Travel::default();
        };
        let speed = Vector3::from_array(spot.map(Glide::speed));
        let seen = ride.pose().rotation.inverse() * speed;
        // In its own sizes; while it rests on its spot it does not move at all.
        let size = self.figure.get_scale().x;
        let speed = Vector2::new(seen.x, seen.y) / size;
        if speed.length() < 0.05 {
            return Travel::default();
        }
        Travel::Hovering(speed)
    }

    fn set_off(&mut self) {}

    fn request(&mut self) -> Option<Request> {
        if self.closing && !self.told {
            self.told = true;
            return Some(Request::Show(View::Off));
        }
        if self.resized?.elapsed() < SETTLED {
            return None;
        }
        self.resized = None;
        let mut window = self.window();
        if window.get_mode() != Mode::WINDOWED {
            return None;
        }
        self.given = in_format(self.size, self.given, self.format());
        if self.given != self.size {
            window.set_size(self.given);
            self.size = self.given;
            self.head_for_sight();
        }
        let height = self.given.y.cast_unsigned();
        match self.shown? {
            View::RoomTall => self.sizes.tall_height = height,
            _ => self.sizes.wide_height = height,
        }
        Some(Request::Room(self.sizes))
    }

    fn fill_monitors(&mut self, contents: &[Content]) {
        let mut painter = self.to_gd().upcast::<Node>();
        if let Some(mut monitors) = self.monitors.take() {
            // Adding a node calls back into this one.
            self.base_mut();
            monitors.fill(contents, &mut painter);
            self.monitors = Some(monitors);
        }
        if let Sight::Monitor(number) = self.sight
            && !self.is_on(number)
        {
            self.look_at(Sight::Room);
        }
        let is_session = |content: &&Content| matches!(content, Content::Session(_));
        let agents = contents.iter().filter(is_session).count().min(PLACES);
        if agents != self.agents {
            self.agents = agents;
            self.head_for_sight();
        }
    }

    fn light_up(&mut self, glow: Glow) {
        if glow == self.glow {
            return;
        }
        self.glow = glow;
        self.hologram_light.set_color(glow.colour);
        self.hologram_light.set_param(
            godot::classes::light_3d::Param::ENERGY,
            self.hologram_energy * glow.strength,
        );
        if let Some(monitors) = &mut self.monitors {
            monitors.take_over(glow.colour);
        }
    }
}

impl RoomWindow {
    fn window(&self) -> Gd<Window> {
        let window = self.base().get_window();
        window.expect("a node in the tree has a window")
    }

    /// Width to height of the window the user has chosen.
    fn format(&self) -> (u32, u32) {
        if self.shown == Some(View::RoomTall) {
            (9, 16)
        } else {
            (16, 9)
        }
    }

    /// Makes the window an ordinary one, as large as the user wants and the screen allows.
    fn fit_window(&mut self) {
        let (across, down) = self.format();
        let height = if self.shown == Some(View::RoomTall) {
            self.sizes.tall_height
        } else {
            self.sizes.wide_height
        };
        let mut window = self.window();
        // Before the first picture it was the invisible window of the mascot.
        window.set_title("Riggy");
        window.set_transparent_background(false);
        window.set_flag(Flags::TRANSPARENT, false);
        window.set_flag(Flags::BORDERLESS, false);
        let free = DisplayServer::singleton().screen_get_usable_rect();
        let mut size = Vector2::new(height as f32 * across as f32 / down as f32, height as f32);
        if free.size.x > 0 && free.size.y > 0 {
            let most = Vector2::new(free.size.x as f32, free.size.y as f32) * SCREEN_PART;
            size *= (most.x / size.x).min(most.y / size.y).min(1.0);
        }
        let size = Vector2i::new(size.x.round() as i32, size.y.round() as i32);
        if window.get_size() != size {
            window.set_size(size);
            window.move_to_center();
        }
        self.given = size;
        self.size = size;
        self.resized = None;
        self.fitted = Some(Instant::now());
    }

    /// Tells the window manager that the window keeps its format when the user resizes it. KWin ignores that since version 6, so the window also snaps to its format by itself.
    fn keep_format(&mut self) {
        if self
            .fitted
            .is_some_and(|time| time.elapsed() > HINTS_WRITTEN)
        {
            self.fitted = None;
            if let (Some(number), Some(manager)) = (self.number, &self.manager) {
                manager.keep_format(number, self.format());
            }
        }
    }

    /// Notices that the user resizes the window.
    fn watch_size(&mut self) {
        let size = self.window().get_size();
        if self.shown.is_some() && size != self.size {
            self.size = size;
            self.resized = Some(Instant::now());
            // In front of a monitor the distance depends on the format of the window.
            self.head_for_sight();
        }
    }

    fn watch_screen_lock(&mut self) {
        let locked = match &self.manager {
            Some(manager) => manager.surroundings().locked,
            None => false,
        };
        if locked != self.locked {
            self.locked = locked;
            RenderingServer::singleton().set_render_loop_enabled(!locked);
        }
    }

    /// The node of the room with this name in one of its groups, or in the other format if there is only one.
    fn marked(&self, group: &str, wide: &str, tall: &str) -> Option<Gd<Node3D>> {
        let room = self.room.as_ref()?;
        let node = |name: &str| room.try_get_node_as::<Node3D>(&format!("{group}/{name}"));
        if self.shown == Some(View::RoomTall) {
            node(tall).or_else(|| node(wide))
        } else {
            node(wide)
        }
    }

    fn overview(&self) -> Option<Gd<Camera3D>> {
        self.marked("Cameras", "wide", "tall")?.try_cast().ok()
    }

    /// Where the camera belongs now.
    fn goal(&self) -> Option<Pose> {
        let overview = self.overview()?;
        let size = self.window().get_size();
        let format = size.x as f32 / size.y.max(1) as f32;
        Some(match self.sight {
            Sight::Room => {
                let whole = Pose::of(overview.get_global_transform(), overview.get_fov());
                let closest = whole.close_to(&self.places(), format);
                whole.towards(closest, self.closeness)
            }
            Sight::Monitor(number) => self.surfaces.get(number)?.view(overview.get_fov(), format),
        })
    }

    /// The outlines of what the closest picture holds: the monitors of the agents and the Riggies next to them. Without an agent it is the same as with one.
    fn places(&self) -> Vec<Vector3> {
        let agents = self.agents.max(1);
        let monitors = self.surfaces.iter().take(agents).flat_map(Surface::corners);
        let spots = FLOATING.iter().take(agents);
        let spots = spots.filter_map(|(wide, tall)| self.marked("Spots", wide, tall));
        let riggies = spots.flat_map(|spot| {
            let middle = spot.get_global_position();
            [Vector3::LEFT, Vector3::RIGHT, Vector3::UP, Vector3::DOWN]
                .map(|side| middle + side * REACH)
        });
        monitors.chain(riggies).collect()
    }

    /// Changes how close the picture is by this part of the whole way.
    fn zoom(&mut self, part: f32) {
        let closeness = (self.closeness + part).clamp(0.0, 1.0);
        if self.sight == Sight::Room && closeness != self.closeness {
            self.closeness = closeness;
            self.head_for_sight();
        }
    }

    fn press(&mut self, button: &Gd<InputEventMouseButton>) {
        let pressed = button.is_pressed();
        match button.get_button_index() {
            MouseButton::LEFT if pressed => {
                let sight = self.monitor_at(button.get_position());
                // A click into the monitor the user looks at is meant for what it shows.
                self.look_at(sight.map_or(Sight::Room, Sight::Monitor));
            }
            MouseButton::RIGHT => self.is_turned = pressed,
            MouseButton::WHEEL_UP if pressed => self.zoom(NOTCH),
            MouseButton::WHEEL_DOWN if pressed => self.zoom(-NOTCH),
            _ => {}
        }
    }

    fn head_for_sight(&mut self) {
        if let (Some(goal), Some(ride)) = (self.goal(), &mut self.ride) {
            ride.head_for(goal);
        }
    }

    fn look_at(&mut self, sight: Sight) {
        if self.sight != sight {
            self.sight = sight;
            self.head_for_sight();
        }
    }

    fn move_camera(&mut self, delta: f32) {
        let Some(ride) = &mut self.ride else {
            return;
        };
        ride.go_on(delta);
        let pose = ride.pose();
        // In front of a monitor the picture stays still.
        let goal = if self.sight == Sight::Room {
            self.mouse * PARALLAX
        } else {
            Vector2::ZERO
        };
        self.aside.x = eased(self.aside.x, goal.x, PARALLAX_RATE, delta);
        self.aside.y = eased(self.aside.y, goal.y, PARALLAX_RATE, delta);
        let mut place = pose.transform();
        place.origin += place.basis * Vector3::new(self.aside.x, self.aside.y, 0.0);
        self.camera.set_global_transform(place);
        self.camera.set_fov(pose.opening);
    }

    /// Lets Riggy float to its spot and look at the user.
    fn move_figure(&mut self, delta: f32) {
        let Some(home) = self.marked("Spots", "home", "home_tall") else {
            return;
        };
        let goal = home.get_global_position().to_array();
        let spot = self.spot.get_or_insert_with(|| goal.map(Glide::at));
        for (glide, goal) in spot.iter_mut().zip(goal) {
            *glide = glide.towards(goal, FLOAT_RATE, delta);
        }
        let position = Vector3::from_array(spot.map(|glide| glide.place));
        let size = self.figure.get_scale();
        let to_camera = self.camera.get_global_position() - position;
        // Only so far up and down that it does not tip over when the camera is close.
        let level = Vector2::new(to_camera.x, to_camera.z).length().max(0.5);
        let height = to_camera.y.clamp(-0.6 * level, 0.6 * level);
        let gaze = Vector3::new(to_camera.x, height, to_camera.z);
        if gaze.length() < 0.1 {
            return;
        }
        let looks = Basis::looking_at_ex(gaze)
            .use_model_front(true)
            .done()
            .get_quaternion();
        let before = self.facing.unwrap_or(looks);
        let facing = before.slerp(looks, 1.0 - (-FLOAT_RATE * delta).exp());
        self.facing = Some(facing);
        let turned = Basis::from_quaternion(facing) * self.turn.basis();
        let basis = turned * Basis::from_scale(size);
        self.figure
            .set_global_transform(Transform3D::new(basis, position));
        let front = turned.col_c() * size.x;
        self.hologram_light.set_global_position(position + front);
        self.shadow.set_global_position(position);
    }

    fn is_on(&self, monitor: usize) -> bool {
        let monitors = self.monitors.as_ref();
        monitors.is_some_and(|monitors| monitors.is_on(monitor))
    }

    /// The monitor there, if it has something to show.
    fn monitor_at(&self, point: Vector2) -> Option<usize> {
        let from = self.camera.project_ray_origin(point);
        let along = self.camera.project_ray_normal(point);
        first_hit(&self.surfaces, from, along).filter(|&monitor| self.is_on(monitor))
    }

    /// Follows the mouse a little, and shows that monitors can be clicked.
    fn point_at(&mut self, point: Vector2) {
        let half = self.window().get_size();
        let half = Vector2::new(half.x as f32, half.y as f32) / 2.0;
        let from_middle = (point - half) / half;
        self.mouse = Vector2::new(
            from_middle.x.clamp(-1.0, 1.0),
            (-from_middle.y).clamp(-1.0, 1.0),
        );
        self.looked_around = Some(Instant::now());
        let clickable = self.sight == Sight::Room && self.monitor_at(point).is_some();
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

/// The size in this format that is meant when the user makes a window of the size `before` as large as `size`: the side that has changed more counts.
fn in_format(size: Vector2i, before: Vector2i, (across, down): (u32, u32)) -> Vector2i {
    let format = across as f32 / down as f32;
    let change = |now: i32, before: i32| (now as f32 / before.max(1) as f32).ln().abs();
    let height = if change(size.x, before.x) > change(size.y, before.y) {
        size.x as f32 / format
    } else {
        size.y as f32
    };
    let height = height.round().max(1.0);
    Vector2i::new((height * format).round() as i32, height as i32)
}

/// The scene of the room, from its pack if it has one.
fn furnished_room() -> Result<Gd<Node3D>, String> {
    let room = start::room().ok_or("there is no room to show")?;
    if let Some(pack) = &room.pack {
        // The names of its resources are in a list of the same name as Riggy's own, which Godot then reads anew.
        let loaded = ProjectSettings::singleton()
            .load_resource_pack_ex(pack)
            .replace_files(true)
            .done();
        if !loaded {
            return Err(format!("cannot read the room {pack}"));
        }
    }
    let scene = try_load::<PackedScene>(&room.scene)
        .map_err(|err| format!("cannot open the room: {err}"))?;
    let room = scene.try_instantiate_as::<Node3D>();
    room.ok_or_else(|| "the room is empty".into())
}

/// Everything that can be seen below `node`.
fn put_on_layer(node: &Gd<Node>, layer: u32) {
    if let Ok(mut seen) = node.clone().try_cast::<VisualInstance3D>() {
        seen.set_layer_mask(layer);
    }
    for child in node.get_children().iter_shared() {
        put_on_layer(&child, layer);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_snaps_to_its_format() {
        let before = Vector2i::new(1280, 720);
        let snapped = |x, y| in_format(Vector2i::new(x, y), before, (16, 9)).to_tuple();
        assert_eq!(snapped(1280, 720), (1280, 720));
        assert_eq!(snapped(1600, 720), (1600, 900));
        assert_eq!(snapped(1280, 540), (960, 540));
        // Both sides have changed, the lower one more.
        assert_eq!(snapped(1080, 600), (1067, 600));
    }
}
