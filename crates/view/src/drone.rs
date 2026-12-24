//! Riggy itself: the drone.

use godot::classes::{AnimationPlayer, INode3D, MeshInstance3D, Node3D};
use godot::global::randf_range;
use godot::prelude::*;
use riggy_domain::agent::AgentState;
use riggy_domain::look::{Look, Rgb};

use crate::avatar::{AvatarRig, Gaze};
use crate::motion::{Turn, eased};

/// The mood without an agent; the others are called like the agent's states.
const IDLE: &str = "idle";
const BLINK: &str = "blink";

/// Seconds between two blinks and between two glances, at least and at most.
const BLINKS: (f64, f64) = (2.5, 7.0);
const GLANCES: (f64, f64) = (2.5, 8.0);
/// How far it glances to the side and up or down, in radians.
const GLANCE: (f64, f64) = (0.45, 0.16);
/// How far the face turns in its socket.
const FACE_LIMIT: f32 = 0.14;

/// How fast the light follows a voice that gets louder or quieter.
const VOICE_RISE: f32 = 25.0;
const VOICE_FALL: f32 = 8.0;
/// How much brighter the loudest voice makes the light, and how far it spreads the wings.
const VOICE_LIGHT: f32 = 1.2;
const VOICE_WINGS: f32 = 0.16;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
pub struct Drone {
    base: Base<Node3D>,
    /// Has one animation per state of the agent, and `idle`.
    #[export]
    moods: OnEditor<Gd<AnimationPlayer>>,
    /// Has the animation `blink`.
    #[export]
    lids: OnEditor<Gd<AnimationPlayer>>,
    /// The whole drone, which turns where it looks.
    #[export]
    body: OnEditor<Gd<Node3D>>,
    #[export]
    face: OnEditor<Gd<Node3D>>,
    #[export]
    left_wing: OnEditor<Gd<Node3D>>,
    #[export]
    right_wing: OnEditor<Gd<Node3D>>,
    meshes: Vec<Gd<MeshInstance3D>>,
    look: Look,
    #[init(val = Gaze::Around)]
    gaze: Gaze,
    /// Where it looks now: to its left and down.
    glance: Vector2,
    to_the_left: Turn,
    down: Turn,
    next_blink: f64,
    next_glance: f64,
    voice: f32,
    voice_goal: f32,
}

#[godot_api]
impl INode3D for Drone {
    fn ready(&mut self) {
        let body = self.body.clone();
        self.meshes = meshes(&body.upcast());
        self.next_blink = randf_range(BLINKS.0, BLINKS.1);
        self.show_mood(None);
        self.dress(&Look::default());
    }

    fn process(&mut self, delta: f64) {
        self.next_blink -= delta;
        if self.next_blink < 0.0 {
            self.next_blink = randf_range(BLINKS.0, BLINKS.1);
            self.lids.play_ex().name(BLINK).done();
        }
        self.turn(delta);
        self.shine(delta as f32);
    }
}

#[godot_dyn]
impl AvatarRig for Drone {
    fn show_mood(&mut self, mood: Option<AgentState>) {
        let name = mood.map_or(IDLE, AgentState::name);
        self.moods.play_ex().name(name).done();
    }

    fn look(&mut self, gaze: Gaze) {
        self.gaze = gaze;
        self.next_glance = 0.0;
    }

    fn hear_voice(&mut self, level: f32) {
        self.voice_goal = level;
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
        self.set_lights();
    }
}

impl Drone {
    /// Turns the face and then the body to where it looks.
    fn turn(&mut self, delta: f64) {
        self.next_glance -= delta;
        if self.next_glance < 0.0 {
            self.next_glance = randf_range(GLANCES.0, GLANCES.1);
            self.glance = Vector2::new(
                randf_range(-GLANCE.0, GLANCE.0) as f32,
                randf_range(-GLANCE.1, GLANCE.1) as f32,
            );
        }
        if self.gaze == Gaze::User {
            self.glance = self.to_camera().unwrap_or(self.glance);
        }
        let delta = delta as f32;
        self.to_the_left = self.to_the_left.towards(self.glance.x, FACE_LIMIT, delta);
        self.down = self.down.towards(self.glance.y, FACE_LIMIT, delta);
        let (left, down) = (self.to_the_left, self.down);
        self.body
            .set_rotation(Vector3::new(down.body, left.body, 0.0));
        self.face
            .set_rotation(Vector3::new(down.face, left.face, 0.0));
    }

    /// The direction to the user, who is where the camera is.
    fn to_camera(&self) -> Option<Vector2> {
        let camera = self.base().get_viewport()?.get_camera_3d()?;
        let way = self.base().to_local(camera.get_global_position());
        Some(Vector2::new(
            way.x.atan2(way.z),
            -way.y.atan2(way.x.hypot(way.z)),
        ))
    }

    /// Lets the light and the wings follow the voice.
    fn shine(&mut self, delta: f32) {
        let rate = if self.voice_goal > self.voice {
            VOICE_RISE
        } else {
            VOICE_FALL
        };
        let voice = eased(self.voice, self.voice_goal, rate, delta);
        if (voice - self.voice).abs() < 1e-4 {
            return;
        }
        self.voice = voice;
        let spread = voice * VOICE_WINGS;
        self.left_wing.set_rotation(Vector3::new(0.0, spread, 0.0));
        self.right_wing
            .set_rotation(Vector3::new(0.0, -spread, 0.0));
        self.set_lights();
    }

    fn set_lights(&mut self) {
        let voice = 1.0 + VOICE_LIGHT * self.voice;
        let (hologram, body) = (
            self.look.holo_strength * voice,
            self.look.body_light_strength * voice,
        );
        self.set_look("holo_strength", &hologram.to_variant());
        self.set_look("body_light_strength", &body.to_variant());
    }

    /// Sets a value of `look.gdshaderinc` for this drone only.
    fn set_look(&mut self, name: &str, value: &Variant) {
        for mesh in &mut self.meshes {
            mesh.set_instance_shader_parameter(name, value);
        }
    }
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
