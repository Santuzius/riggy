//! Riggy itself: the drone.

use fastrand::Rng;
use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::classes::{AnimationPlayer, ArrayMesh, INode3D, MeshInstance3D, Node3D};
use godot::prelude::*;
use riggy_domain::agent::AgentState;
use riggy_domain::look::{Look, Rgb};

use crate::avatar::AvatarRig;
use crate::hologram::{Hologram, Shown};
use crate::motion::{Glide, eased};
use crate::pictures::Picture;

/// The animations besides those that are called like the agent's states.
const IDLE: &str = "idle";
const SPEAKING: &str = "speaking";
const STILL: &str = "still";

/// Seconds after which a finished agent is forgotten and Riggy is idle.
const DONE_FOR: f64 = 120.0;

/// Seconds between two glances, at least and at most.
const GLANCES: (f32, f32) = (3.0, 9.0);
/// How far it glances to the side and up or down, in radians, while it is idle and while it works.
const GLANCE: Vector2 = Vector2::new(0.45, 0.16);
const WORKING_GLANCE: Vector2 = Vector2::new(0.2, 0.08);
/// How fast it turns by itself, and when the user wants it to look straight ahead.
const TURN_RATE: f32 = 3.5;
const STILL_RATE: f32 = 7.0;

/// How far it looks up or down, turns and leans to where it flies, in radians, when it is very fast.
const FLIGHT: Vector3 = Vector3::new(0.35, 0.7, 0.4);
/// The speed at which it does half of that and spreads its wings, in its own sizes per second.
const FLIGHT_SPEED: f32 = 2.0;

/// How fast the light follows a voice that gets louder or quieter.
const VOICE_RISE: f32 = 25.0;
const VOICE_FALL: f32 = 10.0;
/// How bright ring and ray are while Riggy speaks, between two words and at the loudest; 1 is their usual light.
const VOICE_LIGHT: (f32, f32) = (0.05, 2.2);
/// How fast the light changes between its usual strength and that of the voice, and between the ring and a picture.
const SPEAKING_RATE: f32 = 7.0;
const FADE_RATE: f32 = 25.0;

/// How far the wings spread, in radians, and the speed in radians per second at which they do.
const WINGS: f32 = 0.3;
const WINGS_SPEED: f32 = 0.9;
const WINGS_RISE: f32 = 8.0;
const WINGS_FALL: f32 = 3.0;

/// How far the light of a stroke reaches beyond it; the shader knows the same number.
const GLOW: f32 = 0.09;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
pub struct Drone {
    base: Base<Node3D>,
    /// Has one animation per state of the agent, `idle`, `speaking` and `still`.
    #[export]
    moods: OnEditor<Gd<AnimationPlayer>>,
    /// The whole drone, which turns where it looks.
    #[export]
    body: OnEditor<Gd<Node3D>>,
    #[export]
    left_wing: OnEditor<Gd<Node3D>>,
    #[export]
    right_wing: OnEditor<Gd<Node3D>>,
    /// The main hologram: the ring, the ray that projects it, and the pictures in the place of the ring.
    #[export]
    ring: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    haze: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    ray: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    picture: OnEditor<Gd<MeshInstance3D>>,
    meshes: Vec<Gd<MeshInstance3D>>,
    look: Look,
    #[init(val = Rng::new())]
    rng: Rng,
    mood: Option<AgentState>,
    /// Seconds until a finished agent is forgotten.
    done_for: f64,
    speaking: bool,
    still: bool,
    /// To the right and up, in its own sizes per second.
    flight: Vector2,
    /// The animation that plays.
    playing: &'static str,
    /// Where it looks: to its left and down.
    glance: Vector2,
    to_the_left: Glide,
    down: Glide,
    next_glance: f32,
    /// Where it pointed in the last picture.
    attitude: Option<Quaternion>,
    wings: Vector2,
    #[init(val = Hologram::new(Rng::new()))]
    hologram: Hologram,
    lights: Lights,
    voice_goal: f32,
}

/// The main hologram's light at one moment, everything from 0 to 1.
#[derive(Clone, Copy, Default, PartialEq)]
struct Lights {
    voice: f32,
    /// How much the light follows the voice.
    speaking: f32,
    ring: f32,
    picture: f32,
    drawn: f32,
    turning: bool,
}

#[godot_api]
impl INode3D for Drone {
    fn ready(&mut self) {
        let body = self.body.clone();
        self.meshes = meshes(&body.upcast());
        self.dress(&Look::default());
    }

    fn process(&mut self, delta: f64) {
        if self.mood == Some(AgentState::Done) {
            self.done_for -= delta;
            if self.done_for < 0.0 {
                self.mood = None;
            }
        }
        let delta = delta as f32;
        self.animate();
        self.turn(delta);
        self.spread_wings(delta);
        self.project(delta);
    }
}

#[godot_dyn]
impl AvatarRig for Drone {
    fn show_mood(&mut self, mood: Option<AgentState>) {
        self.mood = mood;
        self.done_for = DONE_FOR;
    }

    fn speak(&mut self, speaking: bool) {
        self.speaking = speaking;
    }

    fn hear_voice(&mut self, level: f32) {
        self.voice_goal = level;
    }

    fn hold_still(&mut self, still: bool) {
        self.still = still;
    }

    fn fly(&mut self, speed: Vector2) {
        self.flight = speed;
    }

    fn dress(&mut self, look: &Look) {
        self.look = look.clone();
        let colours = [
            ("holo_color", look.holo_color),
            ("paint_primary", look.paint_primary),
            ("paint_secondary", look.paint_secondary),
            ("lid_color", look.lid_color),
            ("nozzle_color", look.nozzle_color),
            ("marking_color", look.marking_color),
            ("stripe_color", look.stripe_color),
            ("stripe_dark_color", look.stripe_dark_color),
        ];
        for (name, colour) in colours {
            self.set_look(name, &linear(colour).to_variant());
        }
        let switches = [
            ("arrows_plain", look.arrows_plain),
            ("stripes_plain", look.stripes_plain),
            ("nozzles_plain", look.nozzles_plain),
        ];
        for (name, on) in switches {
            self.set_look(name, &f32::from(u8::from(on)).to_variant());
        }
        self.set_look("holo_strength", &look.holo_strength.to_variant());
        self.set_look(
            "body_light_strength",
            &look.body_light_strength.to_variant(),
        );
        self.shine();
    }
}

impl Drone {
    fn animate(&mut self) {
        let name = if self.still {
            STILL
        } else if self.speaking {
            SPEAKING
        } else {
            self.mood.map_or(IDLE, AgentState::name)
        };
        if name != self.playing {
            self.playing = name;
            self.moods.play_ex().name(name).done();
        }
    }

    /// Turns to where it looks. The user has turned it so that it sees them when it looks straight ahead.
    fn turn(&mut self, delta: f32) {
        let reach = match self.mood {
            _ if self.still || self.speaking || self.flight != Vector2::ZERO => Vector2::ZERO,
            Some(AgentState::Question | AgentState::Plan) => Vector2::ZERO,
            Some(AgentState::Working) => WORKING_GLANCE,
            Some(AgentState::Done) | None => GLANCE,
        };
        self.next_glance -= delta;
        if self.next_glance < 0.0 {
            let mut random = || self.rng.f32();
            self.next_glance = GLANCES.0 + (GLANCES.1 - GLANCES.0) * random();
            self.glance = Vector2::new(2.0 * random() - 1.0, 2.0 * random() - 1.0);
        }
        let goal = self.glance * reach;
        let rate = if self.still { STILL_RATE } else { TURN_RATE };
        self.to_the_left = self.to_the_left.towards(goal.x, rate, delta);
        self.down = self.down.towards(goal.y, rate, delta);
        let rotation = Vector3::new(self.down.place, self.to_the_left.place, 0.0);
        let looks = Basis::from_euler(EulerOrder::YXZ, rotation);
        // The user sees it lean to where it flies, wherever it looks.
        let turned = self.base().get_global_basis().orthonormalized();
        let leans = turned.transposed() * leaning(self.flight) * turned;
        self.body.set_basis(leans * looks);
    }

    /// Spreads the wings while it flies or turns, whoever turns it, and the outer one further.
    fn spread_wings(&mut self, delta: f32) {
        let attitude = self.body.get_global_basis().orthonormalized();
        let attitude = attitude.get_quaternion();
        let before = self.attitude.replace(attitude).unwrap_or(attitude);
        let speed = before.angle_to(attitude) / delta.max(1e-3) / WINGS_SPEED;
        let to_the_left = (before.inverse() * attitude).y.signum() * speed;
        let side = 0.4 * to_the_left.clamp(-1.0, 1.0);
        let speed = speed + self.flight.length() / FLIGHT_SPEED;
        let goal = Vector2::new(speed - side, speed + side);
        let follow = |now: f32, goal: f32| {
            let goal = goal.clamp(0.0, 1.0);
            let rate = if goal > now { WINGS_RISE } else { WINGS_FALL };
            eased(now, goal, rate, delta)
        };
        self.wings = Vector2::new(follow(self.wings.x, goal.x), follow(self.wings.y, goal.y));
        let (left, right) = (self.wings.x * WINGS, self.wings.y * WINGS);
        self.left_wing.set_rotation(Vector3::new(0.0, left, 0.0));
        self.right_wing.set_rotation(Vector3::new(0.0, -right, 0.0));
    }

    /// Lets the main hologram show what belongs to the mood, and follow the voice.
    fn project(&mut self, delta: f32) {
        self.hologram.show(self.mood, self.speaking);
        if let Some(picture) = self.hologram.after(delta) {
            self.picture.set_mesh(&mesh(&picture));
        }
        let shown = self.hologram.shown();
        let now = self.lights;
        let rate = if self.voice_goal > now.voice {
            VOICE_RISE
        } else {
            VOICE_FALL
        };
        let part = |on: bool| f32::from(u8::from(on));
        let follow = |now: f32, goal: f32, rate: f32| {
            let next = eased(now, goal, rate, delta);
            // Comes to rest at some time, so that nothing has to be set any more.
            if (next - goal).abs() < 1e-3 {
                goal
            } else {
                next
            }
        };
        let lights = Lights {
            voice: follow(now.voice, self.voice_goal, rate),
            speaking: follow(now.speaking, part(self.speaking), SPEAKING_RATE),
            ring: follow(now.ring, part(shown != Shown::Picture), FADE_RATE),
            picture: follow(now.picture, part(shown == Shown::Picture), FADE_RATE),
            drawn: self.hologram.drawn(),
            turning: shown == Shown::Loading,
        };
        if lights != now {
            self.lights = lights;
            self.shine();
        }
    }

    /// Sets the light of the main hologram. All other lights are constant.
    fn shine(&mut self) {
        let lights = self.lights;
        let (dark, bright) = VOICE_LIGHT;
        let voice = dark + (bright - dark) * lights.voice;
        let ray = self.look.holo_strength * (1.0 + (voice - 1.0) * lights.speaking);
        let strengths = [
            (&mut self.ring, ray * lights.ring),
            (&mut self.haze, ray * lights.ring),
            (&mut self.ray, ray),
            (&mut self.picture, self.look.holo_strength * lights.picture),
        ];
        for (mesh, strength) in strengths {
            mesh.set_instance_shader_parameter("holo_strength", &strength.to_variant());
        }
        let turning = f32::from(u8::from(lights.turning));
        self.ring
            .set_instance_shader_parameter("turning", &turning.to_variant());
        self.picture
            .set_instance_shader_parameter("drawn", &lights.drawn.to_variant());
    }

    /// Sets a value of `look.gdshaderinc` for this drone only.
    fn set_look(&mut self, name: &str, value: &Variant) {
        for mesh in &mut self.meshes {
            mesh.set_instance_shader_parameter(name, value);
        }
    }
}

/// How it turns and leans while it flies at this speed, as the user sees it.
fn leaning(flight: Vector2) -> Basis {
    let part = flight / (FLIGHT_SPEED + flight.length());
    let turn = Vector3::new(-part.y, part.x, -part.x) * FLIGHT;
    let axis = turn.try_normalized().unwrap_or(Vector3::UP);
    Basis::from_axis_angle(axis, turn.length())
}

/// The picture as `picture.gdshader` draws it: a rectangle per stroke, with enough space for its glow.
fn mesh(picture: &Picture) -> Gd<ArrayMesh> {
    let mut points = PackedVector3Array::new();
    let mut places = PackedVector2Array::new();
    let mut sizes = PackedVector2Array::new();
    let mut times = PackedColorArray::new();
    let mut corners = PackedInt32Array::new();
    for stroke in picture {
        let way = stroke.to - stroke.from;
        let length = way.length();
        let along = way.try_normalized().unwrap_or(Vector2::RIGHT);
        let across = Vector2::new(-along.y, along.x);
        let margin = stroke.width / 2.0 + GLOW;
        let first = points.len() as i32;
        // Where another stroke goes on, both end at the line that halves the corner.
        let start = |y: f32| {
            let bend = stroke.joined.0;
            bend.map_or(-margin, |angle| y * (angle / 2.0).tan())
        };
        let end = |y: f32| {
            let bend = stroke.joined.1;
            length + bend.map_or(margin, |angle| -y * (angle / 2.0).tan())
        };
        for (x, y) in [
            (start(-margin), -margin),
            (end(-margin), -margin),
            (end(margin), margin),
            (start(margin), margin),
        ] {
            let point = stroke.from + along * x + across * y;
            points.push(Vector3::new(point.x, point.y, 0.0));
            places.push(Vector2::new(x, y));
            sizes.push(Vector2::new(length, stroke.width));
            times.push(Color::from_rgba(
                stroke.drawn.0,
                stroke.drawn.1,
                stroke.light,
                f32::from(u8::from(stroke.flows)),
            ));
        }
        corners.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    let mut arrays = VarArray::new();
    arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    let mut set = |kind: ArrayType, values: &Variant| arrays.set(kind.ord() as usize, values);
    set(ArrayType::VERTEX, &points.to_variant());
    set(ArrayType::TEX_UV, &places.to_variant());
    set(ArrayType::TEX_UV2, &sizes.to_variant());
    set(ArrayType::COLOR, &times.to_variant());
    set(ArrayType::INDEX, &corners.to_variant());
    let mut mesh = ArrayMesh::new_gd();
    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    mesh
}

/// All meshes below `node`.
fn meshes(node: &Gd<Node>) -> Vec<Gd<MeshInstance3D>> {
    let own = node.clone().try_cast::<MeshInstance3D>().ok();
    let children = node.get_children();
    own.into_iter()
        .chain(children.iter_shared().flat_map(|child| meshes(&child)))
        .collect()
}

/// The colour as the shaders calculate with it.
fn linear(colour: Rgb) -> Vector3 {
    let [red, green, blue] = colour.channels();
    let linear = Color::from_rgb(red, green, blue).srgb_to_linear();
    Vector3::new(linear.r, linear.g, linear.b)
}
