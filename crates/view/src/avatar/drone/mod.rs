//! Riggy itself: the drone.

mod flying;
mod looking;
mod projecting;
mod shining;
#[cfg(test)]
mod tests;

use fastrand::Rng;
use godot::classes::{AnimationPlayer, INode3D, MeshInstance3D, Node3D};
use godot::prelude::*;
use riggy_domain::agent::{AgentState, Present};
use riggy_domain::look::Look;

use crate::avatar::camera::{self, Focus};
use crate::avatar::iris::Iris;
use crate::avatar::lids::Lid;
use crate::avatar::mood::Mood;
use crate::avatar::sway::Sway;
use crate::avatar::{Act, AvatarRig, Noticed, Travel};
use crate::hologram::Hologram;
use crate::hologram::pictures::Picture;
use crate::motion::Glide;
use projecting::corners;
use shining::{Lights, linear, meshes};

/// The animations besides those that are called like the states of the agent.
const IDLE: &str = "idle";
const SPEAKING: &str = "speaking";
const STILL: &str = "still";
/// Seconds between two glances, at least and at most.
const GLANCES: (f32, f32) = (3.0, 9.0);
const ON_COURSE: f32 = 0.6;
/// The light around it until it is told another one: that of a dark desktop.
const DIM: f32 = 0.05;

#[derive(GodotClass)]
#[class(base = Node3D, init)]
pub struct Drone {
    base: Base<Node3D>,
    /// Has one animation per state of the agent, except for waiting, `idle`, `speaking` and `still`.
    #[export]
    moods: OnEditor<Gd<AnimationPlayer>>,
    /// Lets it float, whatever its mood is.
    #[export]
    floating: OnEditor<Gd<AnimationPlayer>>,
    /// The whole drone, which turns where it looks.
    #[export]
    body: OnEditor<Gd<Node3D>>,
    #[export]
    left_wing: OnEditor<Gd<Node3D>>,
    #[export]
    right_wing: OnEditor<Gd<Node3D>>,
    /// The main hologram: the ring or a picture.
    #[export]
    picture: OnEditor<Gd<MeshInstance3D>>,
    /// The light on its way from the projectors to the picture.
    #[export]
    rays: OnEditor<Gd<MeshInstance3D>>,
    /// The ring that turns when the camera focuses. Has a child `projector_0` to `projector_2` where the light of each projector comes from.
    #[export]
    ring: OnEditor<Gd<Node3D>>,
    /// The barrel of the camera, which slides in and out.
    #[export]
    barrel: OnEditor<Gd<Node3D>>,
    /// The parts of the barrel, among them the front glass with the iris.
    #[export]
    lens: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    upper_lid: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    lower_lid: OnEditor<Gd<MeshInstance3D>>,
    /// The small sign in the corner of the main hologram, and its light on the way there.
    #[export]
    hint: OnEditor<Gd<MeshInstance3D>>,
    #[export]
    hint_rays: OnEditor<Gd<MeshInstance3D>>,
    meshes: Vec<Gd<MeshInstance3D>>,
    look: Look,
    sway: Sway,
    #[init(val = Rng::new())]
    rng: Rng,
    mood: Mood,
    /// What the small sign tells, and how much of it is drawn, from 0 to 1.
    hinted: Option<AgentState>,
    hint_drawn: f32,
    speaking: bool,
    /// The question or plan that has just come, until its movement is over.
    announces: Option<AgentState>,
    still: bool,
    travel: Travel,
    /// Where something is that it would look at if it were idle: to the right and up.
    noticed: Option<Noticed>,
    /// How far it has turned to where it flies, from 0 to 1, and which side that is.
    course: Glide,
    to_the_right: bool,
    /// The animation that plays.
    playing: &'static str,
    /// Where it looks: to its left and down.
    glance: Vector2,
    to_the_left: Glide,
    down: Glide,
    next_glance: f32,
    /// How far away is what it looks at, in metres: while it is idle, and at this moment.
    #[init(val = camera::USER)]
    idle_sight: f32,
    #[init(val = camera::USER)]
    sight: f32,
    focus: Focus,
    optics: Option<Optics>,
    iris: Iris,
    /// How much light is around it.
    #[init(val = DIM)]
    light: f32,
    /// How wide the iris is open.
    opening: f32,
    /// What it did in the last picture.
    acted: Act,
    /// The upper and the lower eyelid.
    lids: [Lid; 2],
    /// What they must not cover: the main picture and the small sign.
    seen: [Picture; 2],
    lid_limits: Option<[f32; 2]>,
    /// The same if it is seen straight from the front.
    lid_goals: [f32; 2],
    /// Where it pointed in the last picture.
    attitude: Option<Quaternion>,
    wings: Vector2,
    #[init(val = Hologram::new(Rng::new()))]
    hologram: Hologram,
    lights: Lights,
    voice_goal: f32,
}

/// What the shaders need to know to draw the hologram on the glass.
#[derive(Clone, Copy, PartialEq)]
struct Optics {
    /// Where the user is while Riggy looks straight ahead.
    eye: Vector3,
    focus: f32,
    /// How large the main hologram is.
    size: f32,
}

#[godot_api]
impl INode3D for Drone {
    fn ready(&mut self) {
        let body = self.body.clone();
        self.meshes = meshes(&body.upcast());
        self.sway = Sway::of(&mut [self.moods.clone(), self.floating.clone()]);
        self.lids = [
            Lid::of(&corners(&self.upper_lid, 1.0)),
            Lid::of(&corners(&self.lower_lid, -1.0)),
        ];
        self.dress(&Look::default());
    }

    fn process(&mut self, delta: f64) {
        let delta = delta as f32;
        if !self.speaking {
            self.mood.go_on(delta);
        }
        self.animate();
        self.turn(delta);
        self.spread_wings(delta);
        self.project(delta);
        self.give_hint(delta);
        self.focus(delta);
        self.open_iris(delta);
        self.hold_lids(delta);
    }
}

#[godot_dyn]
impl AvatarRig for Drone {
    fn work_for(&mut self, agent: Option<&Present>) {
        self.mood = Mood::of(agent, &mut self.rng);
        self.announces = match self.mood.act() {
            Act::Shows(state @ (AgentState::Question | AgentState::Plan)) => Some(state),
            _ => None,
        };
    }

    fn is_lively(&self) -> bool {
        self.speaking || self.mood.act().is_lively() || self.follows().is_some()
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

    fn travel(&mut self, travel: Travel) {
        self.travel = travel;
    }

    fn notice(&mut self, noticed: Option<Noticed>) {
        if self.follows().is_some() && noticed.is_none() {
            // Looks at the user again before it glances anywhere else.
            self.glance = Vector2::ZERO;
            self.idle_sight = camera::USER;
            self.next_glance = GLANCES.0;
        }
        self.noticed = noticed;
    }

    fn is_on_course(&self) -> bool {
        matches!(self.travel, Travel::Flying { .. }) && self.course.place > ON_COURSE
    }

    fn dress(&mut self, look: &Look) {
        self.look = look.clone();
        self.sway.set_strength(look.common.movement);
        let colours = [
            ("holo_color", look.holo_color),
            ("paint_primary", look.common.paint_primary),
            ("paint_secondary", look.paint_secondary),
            ("lid_color", look.common.lid_color),
            ("nozzle_color", look.common.nozzle_color),
            ("marking_color", look.common.marking_color),
            ("stripe_color", look.common.stripe_color),
            ("stripe_dark_color", look.common.stripe_dark_color),
        ];
        for (name, colour) in colours {
            self.set_look(name, &linear(colour).to_variant());
        }
        let switches = [
            ("arrows_plain", look.common.arrows_plain),
            ("stripes_plain", look.common.stripes_plain),
            ("nozzles_plain", look.common.nozzles_plain),
        ];
        for (name, on) in switches {
            self.set_look(name, &f32::from(u8::from(on)).to_variant());
        }
        self.set_look("holo_strength", &look.common.holo_strength.to_variant());
        self.set_look(
            "body_light_strength",
            &look.common.body_light_strength.to_variant(),
        );
        self.shine();
    }

    fn see_light(&mut self, amount: f32) {
        self.light = amount;
    }

    fn hologram_colour(&self) -> Color {
        let [red, green, blue] = self.look.holo_color.channels();
        Color::from_rgb(red, green, blue)
    }
}

impl Drone {
    /// Whether the user has sent it away.
    fn leaves(&self) -> bool {
        matches!(self.travel, Travel::Flying { leaves: true, .. })
    }

    /// What it does itself: whoever leaves has nothing else to do any more.
    fn act(&self) -> Act {
        if self.leaves() {
            Act::Idle
        } else {
            self.mood.act()
        }
    }

    /// Whether it may not look anywhere but at the user.
    fn is_held(&self) -> bool {
        self.still || self.speaking || self.travel != Travel::default()
    }

    fn animate(&mut self) {
        let is_over = |state: AgentState| self.playing == state.name() && !self.moods.is_playing();
        if self.still || self.announces.is_some_and(is_over) {
            self.announces = None;
        }
        let name = if self.still {
            STILL
        } else if let Some(state) = self.announces.filter(|_| !self.leaves()) {
            // Once for each question or plan, and to the end even if the voice begins meanwhile.
            state.name()
        } else if self.speaking {
            SPEAKING
        } else {
            match self.act() {
                // Whoever waits, for the user too, or plays is as relaxed as without work.
                Act::Idle
                | Act::Plays
                | Act::Shows(AgentState::Waiting | AgentState::Question | AgentState::Plan) => IDLE,
                Act::Shows(state) => state.name(),
            }
        };
        if name != self.playing {
            self.playing = name;
            self.moods.play_ex().name(name).done();
        }
    }
}
