//! Riggy itself: the drone.

use std::f32::consts::FRAC_PI_2;

use fastrand::Rng;
use godot::classes::mesh::ArrayType;
use godot::classes::{AnimationPlayer, INode3D, MeshInstance3D, Node3D};
use godot::prelude::*;
use riggy_domain::agent::{AgentState, Present};
use riggy_domain::look::{Look, Rgb};

use crate::avatar::camera::{self, Focus, eye_in_front};
use crate::avatar::iris::Iris;
use crate::avatar::lids::{self, Lid};
use crate::avatar::mood::Mood;
use crate::avatar::sway::Sway;
use crate::avatar::{Act, AvatarRig, Noticed, Travel};
use crate::hologram::pictures::{Picture, signs};
use crate::hologram::{Hologram, Shown, projection};
use crate::motion::{Glide, eased};

/// The animations besides those that are called like the states of the agent.
const IDLE: &str = "idle";
const SPEAKING: &str = "speaking";
const STILL: &str = "still";

/// Seconds between two glances, at least and at most.
const GLANCES: (f32, f32) = (3.0, 9.0);
/// How far it glances to the side and up or down, in radians, while it is idle and while it works.
const GLANCE: Vector2 = Vector2::new(0.45, 0.16);
const WORKING_GLANCE: Vector2 = Vector2::new(0.2, 0.08);
/// How far it turns after what happens at the edge of its game, and how often it looks at the user instead, from 0 to 1.
const WATCHING: Vector2 = Vector2::new(0.2, 0.14);
const LOOKS_UP: f32 = 0.25;
/// How far in front of it is what catches its eye, in its own sizes: the closer, the further it turns to look there.
const NOTICED: f32 = 0.35;
/// How far it turns at most for that from where the user has turned it, to each side and up or down, in radians.
const NOTICING_LIMIT: Vector2 = Vector2::new(2.0, 1.5);
/// How far the camera looks then, in metres, for something right in front of it and for each of its own sizes beside.
const NOTICED_SIGHT: (f32, f32) = (0.2, 0.2);
/// How far away is what it looks at while it is idle, in metres, at least and at most.
const IDLE_SIGHTS: (f32, f32) = (0.5, camera::FAR);
/// How much smaller the ring is when the camera looks as far as it can: the further away something is, the less of it the camera sees.
const RING_SHRINKS: f32 = 0.3;
/// How large it is beside a small sign, compared with its usual size.
const RING_BESIDE_HINT: f32 = 0.85;
/// How fast it turns by itself, and when the user wants it to look straight ahead.
const TURN_RATE: f32 = 3.5;
const STILL_RATE: f32 = 7.0;
/// The same while it follows what catches its eye, and which part of the way it turns there: its eye does the rest.
const NOTICING_RATE: f32 = 3.3;
const FOLLOWING: f32 = 0.7;

/// How far it looks up or down, turns and leans to where it flies, in radians, when it is very fast.
const FLIGHT: Vector3 = Vector3::new(0.35, 0.7, 0.4);
/// The speed at which it does half of that and spreads its wings, in its own sizes per second.
const FLIGHT_SPEED: f32 = 2.0;
/// How far it lowers its nose, in radians, when it flies forward very fast.
const DIVE: f32 = 0.45;
/// How fast it turns to where it flies, and the part of the turn after which it sets off.
const COURSE_RATE: f32 = 7.0;
const ON_COURSE: f32 = 0.6;

/// How long it takes to draw the small sign, in seconds.
const HINT_DRAWN: f32 = 0.6;

/// How fast the limits of the eyelids follow another picture, and how far up or down Riggy may be seen from for them, in radians.
const LIDS_RATE: f32 = 9.0;
const LIDS_SEEN_FROM: f32 = 0.35;

/// The light around it until it is told another one: that of a dark desktop.
const DIM: f32 = 0.05;
/// How much brighter the main hologram is in front of a white screen than on a dark desktop, as a part of its usual light, and how fast it gets there.
const BRIGHTER: f32 = 1.0;
const BRIGHTER_RATE: f32 = 2.0;

/// How fast the light follows a voice that gets louder or quieter.
const VOICE_RISE: f32 = 25.0;
const VOICE_FALL: f32 = 10.0;
/// How bright the main hologram is while Riggy speaks, between two words and at the loudest; 1 is their usual light.
const VOICE_LIGHT: (f32, f32) = (0.05, 2.2);
/// How fast the light changes between its usual strength and that of the voice.
const SPEAKING_RATE: f32 = 7.0;

/// How far the wings spread, in radians, and the speed in radians per second at which they do.
const WINGS: f32 = 0.3;
const WINGS_SPEED: f32 = 0.9;
const WINGS_RISE: f32 = 8.0;
const WINGS_FALL: f32 = 3.0;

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

/// The main hologram's light at one moment, everything from 0 to 1.
#[derive(Clone, Copy, Default, PartialEq)]
struct Lights {
    voice: f32,
    /// How much the light follows the voice.
    speaking: f32,
    drawn: f32,
    turning: bool,
    /// How much of the additional light it has that its surroundings call for.
    brighter: f32,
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

    /// What catches its eye, if it has time for it.
    fn follows(&self) -> Option<Noticed> {
        let is_free = self.act() == Act::Idle && !self.is_held();
        self.noticed.filter(|_| is_free)
    }

    /// Whether it flies, or turns to where it will. Before it leaves, its hologram becomes the ring.
    fn flies(&self) -> bool {
        let is_flying = matches!(self.travel, Travel::Flying { .. });
        // One that has just flown in does not turn back.
        let is_turned = self.course.place > ON_COURSE;
        is_flying && (!self.leaves() || is_turned || self.hologram.is_ring())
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

    /// Turns to where it looks. The user has turned it so that it sees them when it looks straight ahead.
    fn turn(&mut self, delta: f32) {
        let is_held = self.is_held();
        let reach = match self.act() {
            _ if is_held => Vector2::ZERO,
            Act::Shows(AgentState::Question | AgentState::Plan) => Vector2::ZERO,
            Act::Shows(AgentState::Working | AgentState::Waiting) => WORKING_GLANCE,
            Act::Shows(AgentState::Done) | Act::Idle => GLANCE,
            Act::Plays => WATCHING,
        };
        self.next_glance -= delta;
        if self.next_glance < 0.0 {
            let mut random = || self.rng.f32();
            self.next_glance = GLANCES.0 + (GLANCES.1 - GLANCES.0) * random();
            self.glance = Vector2::new(2.0 * random() - 1.0, 2.0 * random() - 1.0);
            let (closest, furthest) = IDLE_SIGHTS;
            self.idle_sight = closest * (furthest / closest).powf(random());
        }
        let (looks_at, sight) = match self.hologram.focus() {
            // The game is in front of it, with its left on the right of the user.
            Some(focus) if self.glance.x < 1.0 - 2.0 * LOOKS_UP => {
                (Vector2::new(focus.x, -focus.y), camera::PICTURE)
            }
            Some(_) => (Vector2::ZERO, camera::USER),
            None if self.hologram.shown() != Shown::Ring => (self.glance, camera::PICTURE),
            // The less it is to move, the closer it stays to the user with its eye, too.
            None => {
                let away =
                    (self.idle_sight / camera::USER).powf(self.look.common.movement.min(1.0));
                (self.glance, camera::USER * away)
            }
        };
        let flies = self.flies();
        self.sight = if flies {
            camera::FAR
        } else if is_held && sight != camera::PICTURE {
            camera::USER
        } else {
            sight
        };
        let turned = self.base().get_global_basis().orthonormalized();
        let mut goal = looks_at * reach * self.look.common.movement;
        let mut rate = if self.still { STILL_RATE } else { TURN_RATE };
        if let Some(Noticed { place, speed }) = self.follows() {
            let (closest, further) = NOTICED_SIGHT;
            self.sight = closest + further * place.length();
            goal = turned_to(place, turned) * FOLLOWING;
            rate = NOTICING_RATE * speed;
        }
        self.to_the_left = self.to_the_left.towards(goal.x, rate, delta);
        self.down = self.down.towards(goal.y, rate, delta);
        let rotation = Vector3::new(self.down.place, self.to_the_left.place, 0.0);
        let looks = Basis::from_euler(EulerOrder::YXZ, rotation);
        // The user sees it lean to where it hovers, wherever it looks.
        let speed = self.travel.speed();
        let hovers = leaning(speed) * turned * looks;
        if let Travel::Flying { to_the_right, .. } = self.travel {
            self.to_the_right = to_the_right;
        }
        let goal = f32::from(u8::from(flies));
        self.course = self.course.towards(goal, COURSE_RATE, delta);
        let heads = heading(speed, self.to_the_right).get_quaternion();
        let attitude = hovers.get_quaternion().slerp(heads, self.course.place);
        self.body
            .set_basis(turned.transposed() * Basis::from_quaternion(attitude));
    }

    /// Spreads the wings while it flies or turns, whoever turns it, and the outer one further.
    fn spread_wings(&mut self, delta: f32) {
        let attitude = self.body.get_global_basis().orthonormalized();
        let attitude = attitude.get_quaternion();
        let before = self.attitude.replace(attitude).unwrap_or(attitude);
        let speed = before.angle_to(attitude) / delta.max(1e-3) / WINGS_SPEED;
        let to_the_left = (before.inverse() * attitude).y.signum() * speed;
        let side = 0.4 * to_the_left.clamp(-1.0, 1.0);
        let speed = speed + self.travel.speed().length() / FLIGHT_SPEED;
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

    /// Lets the main hologram show what belongs to what Riggy does, and follow the voice.
    fn project(&mut self, delta: f32) {
        self.hologram.show(self.act(), self.speaking);
        if let Some(picture) = self.hologram.after(delta) {
            let projectors = projectors(&self.ring);
            projected(&picture, &mut self.picture, &mut self.rays, projectors);
            self.see(0, picture);
        }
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
            drawn: self.hologram.drawn(),
            turning: self.hologram.shown() == Shown::Loading,
            brighter: follow(
                now.brighter,
                ((self.light - DIM) / (1.0 - DIM)).clamp(0.0, 1.0),
                BRIGHTER_RATE,
            ),
        };
        if lights != now {
            self.lights = lights;
            self.shine();
        }
    }

    /// Lets the small sign appear and disappear. Its light is constant.
    fn give_hint(&mut self, delta: f32) {
        let hint = self.mood.hint();
        if hint != self.hinted {
            self.hinted = hint;
            self.hint_drawn = 0.0;
            let sign = hint.and_then(signs::of);
            self.hint.set_visible(sign.is_some());
            let sign = sign.map(signs::small).unwrap_or_default();
            if !sign.is_empty() {
                let projectors = projectors(&self.ring);
                projected(&sign, &mut self.hint, &mut self.hint_rays, projectors);
            }
            self.see(1, sign);
        } else if self.hint_drawn >= 1.0 {
            return;
        }
        self.hint_drawn = (self.hint_drawn + delta / HINT_DRAWN).min(1.0);
        let drawn = self.hint_drawn.to_variant();
        for mesh in [&mut self.hint, &mut self.hint_rays] {
            mesh.set_instance_shader_parameter("drawn", &drawn);
        }
    }

    /// Moves the camera to where it sees best what Riggy looks at, and draws the hologram for the user on the glass.
    fn focus(&mut self, delta: f32) {
        self.focus = self.focus.towards(self.sight, delta);
        let user = self.user().map(|user| self.base().to_local(user));
        let eye = eye_in_front(user.unwrap_or(Vector3::BACK));
        let size = match (self.hologram.shown(), self.hinted) {
            (Shown::Picture, _) => 1.0,
            (_, None) => 1.0 - RING_SHRINKS * self.focus.place,
            (_, Some(_)) => RING_BESIDE_HINT * (1.0 - RING_SHRINKS * self.focus.place),
        };
        let now = Optics {
            eye,
            focus: self.focus.place,
            size,
        };
        if self.optics.replace(now) == Some(now) {
            return;
        }
        let turned = Vector3::new(0.0, 0.0, self.focus.turn());
        self.ring.set_rotation(turned);
        self.barrel
            .set_position(Vector3::new(0.0, 0.0, self.focus.front()));
        for mesh in [&mut self.picture, &mut self.rays] {
            mesh.set_instance_shader_parameter("size", &now.size.to_variant());
        }
        for mesh in [&mut self.rays, &mut self.hint_rays] {
            mesh.set_instance_shader_parameter("focus", &now.focus.to_variant());
        }
        for mesh in [
            &mut self.picture,
            &mut self.rays,
            &mut self.hint,
            &mut self.hint_rays,
        ] {
            mesh.set_instance_shader_parameter("eye", &now.eye.to_variant());
        }
    }

    /// Lets the iris follow the light, the focus and what the agent has to tell.
    fn open_iris(&mut self, delta: f32) {
        let act = self.mood.act();
        let is_news = matches!(
            act,
            Act::Shows(AgentState::Question | AgentState::Plan | AgentState::Done)
        );
        if act != self.acted && is_news {
            self.iris.surprise(self.look.common.movement.min(1.0));
        }
        self.acted = act;
        let opening = self.iris.after(self.light, self.focus, delta);
        if opening != self.opening {
            self.opening = opening;
            self.lens
                .set_instance_shader_parameter("opening", &opening.to_variant());
        }
    }

    /// Where the camera of the scene is, through which the user sees it.
    fn user(&self) -> Option<Vector3> {
        let camera = self.base().get_viewport()?.get_camera_3d()?;
        Some(camera.get_global_position())
    }

    /// The hologram shows something else from now on.
    fn see(&mut self, number: usize, picture: Picture) {
        self.seen[number] = picture;
        for (goal, (lid, is_upper)) in self
            .lid_goals
            .iter_mut()
            .zip(self.lids.iter().zip([true, false]))
        {
            let limits = self.seen.iter().map(|seen| lid.limit(seen, is_upper));
            *goal = limits.fold(f32::INFINITY, f32::min);
        }
    }

    /// Stops the eyelids before they cover the hologram. Runs after their animations (`process_priority` in `riggy.tscn`).
    fn hold_lids(&mut self, delta: f32) {
        let user = self.user().map(|user| self.body.to_local(user));
        let user = user.unwrap_or(Vector3::BACK);
        let seen_from = user.y.atan2(user.z).clamp(-LIDS_SEEN_FROM, LIDS_SEEN_FROM);
        let before = self.lid_limits.unwrap_or(self.lid_goals);
        let mut limits = before;
        for (limit, goal) in limits.iter_mut().zip(self.lid_goals) {
            *limit = eased(*limit, goal, LIDS_RATE, delta);
        }
        self.lid_limits = Some(limits);
        let lids = [(&mut self.upper_lid, 1.0), (&mut self.lower_lid, -1.0)];
        for ((lid, side), limit) in lids.into_iter().zip(limits) {
            let limit = lids::seen_from(limit, side * seen_from);
            let mut rotation = lid.get_rotation();
            if side * rotation.x > limit {
                rotation.x = side * limit;
                lid.set_rotation(rotation);
            }
        }
    }

    /// How bright the main hologram is; 1 is its usual light.
    fn hologram_strength(&self) -> f32 {
        let (dark, bright) = VOICE_LIGHT;
        let voice = dark + (bright - dark) * self.lights.voice;
        let surroundings = 1.0 + BRIGHTER * self.lights.brighter;
        self.look.common.holo_strength * surroundings * (1.0 + (voice - 1.0) * self.lights.speaking)
    }

    /// Sets the light of the main hologram. All other lights are constant.
    fn shine(&mut self) {
        let lights = self.lights;
        let values = [
            ("holo_strength", self.hologram_strength()),
            ("drawn", lights.drawn),
            ("turning", f32::from(u8::from(lights.turning))),
        ];
        for mesh in [&mut self.picture, &mut self.rays] {
            for (name, value) in values {
                mesh.set_instance_shader_parameter(name, &value.to_variant());
            }
        }
    }

    /// Sets a value of `look.gdshaderinc` for this drone only.
    fn set_look(&mut self, name: &str, value: &Variant) {
        for mesh in &mut self.meshes {
            mesh.set_instance_shader_parameter(name, value);
        }
    }
}

/// Shows a picture, and the light on its way there.
fn projected(
    picture: &Picture,
    on: &mut Gd<MeshInstance3D>,
    rays: &mut Gd<MeshInstance3D>,
    projectors: [Vector3; 3],
) {
    on.set_mesh(&projection::picture(picture));
    rays.set_mesh(&projection::rays(picture, projectors));
}

/// Where the light of the projectors comes from while their ring is in the middle of its way.
fn projectors(ring: &Gd<Node3D>) -> [Vector3; 3] {
    ["projector_0", "projector_1", "projector_2"]
        .map(|name| ring.get_node_as::<Node3D>(name).get_position())
}

/// All corners of a mesh in the space of its origin, turned upside down if `side` is negative.
fn corners(mesh: &Gd<MeshInstance3D>, side: f32) -> Vec<Vector3> {
    let Some(mesh) = mesh.get_mesh() else {
        return Vec::new();
    };
    let surfaces = 0..mesh.get_surface_count();
    let corners = surfaces.flat_map(|surface| {
        let arrays = mesh.surface_get_arrays(surface);
        let corners = arrays.at(ArrayType::VERTEX.ord() as usize);
        corners.to::<PackedVector3Array>().to_vec()
    });
    corners
        .map(|corner| Vector3::new(corner.x, side * corner.y, corner.z))
        .collect()
}

/// Its attitude while it flies forward to the side at this speed, as the user sees it: in profile, with its nose lowered.
fn heading(flight: Vector2, to_the_right: bool) -> Basis {
    let side = if to_the_right { FRAC_PI_2 } else { -FRAC_PI_2 };
    let dive = DIVE * flight.length() / (FLIGHT_SPEED + flight.length());
    Basis::from_euler(EulerOrder::YXZ, Vector3::new(dive, side, 0.0))
}

/// How it turns and leans while it hovers at this speed, as the user sees it.
fn leaning(flight: Vector2) -> Basis {
    let part = flight / (FLIGHT_SPEED + flight.length());
    let turn = Vector3::new(-part.y, part.x, -part.x) * FLIGHT;
    let axis = turn.try_normalized().unwrap_or(Vector3::UP);
    Basis::from_axis_angle(axis, turn.length())
}

/// How far it turns to its left and down to look at something that the user sees that far to the right and up of it, when the user has turned it like this.
fn turned_to(place: Vector2, turned: Basis) -> Vector2 {
    let seen = Vector3::new(place.x, place.y, NOTICED).normalized();
    let ahead = turned.transposed() * seen;
    let to_the_left = ahead.x.atan2(ahead.z);
    let down = -ahead.y.clamp(-1.0, 1.0).asin();
    Vector2::new(to_the_left, down).clamp(-NOTICING_LIMIT, NOTICING_LIMIT)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_looks_where_the_user_sees_something_however_it_is_turned() {
        for side in [-0.5_f32, 0.0, 0.3] {
            let turned = Basis::from_axis_angle(Vector3::UP, side);
            for (place, direction) in [
                (Vector2::new(0.8, 0.0), 1.0),
                (Vector2::ZERO, 0.0),
                (Vector2::new(-0.8, 0.0), -1.0),
            ] {
                let angles = turned_to(place, turned);
                let seen = side + angles.x;
                assert!((seen - direction * (0.8 / NOTICED).atan()).abs() < 1e-4);
                assert!(angles.y.abs() < 1e-4);
            }
        }
        let away = turned_to(Vector2::ZERO, Basis::from_axis_angle(Vector3::UP, 3.0));
        assert_eq!(away.x.abs(), NOTICING_LIMIT.x);
    }

    #[test]
    fn it_turns_equally_far_in_all_directions() {
        let aside = turned_to(Vector2::new(0.7, 0.0), Basis::IDENTITY).x;
        assert!(aside > 1.0);
        for step in 0..16_u8 {
            let place = Vector2::from_angle(f32::from(step) * FRAC_PI_2 / 4.0) * 0.7;
            let angles = turned_to(place, Basis::IDENTITY);
            let rotation = Vector3::new(angles.y, angles.x, 0.0);
            let ahead = Basis::from_euler(EulerOrder::YXZ, rotation) * Vector3::BACK;
            assert!((ahead.angle_to(Vector3::BACK) - aside).abs() < 1e-3);
            assert!(Vector2::new(ahead.x, ahead.y).angle_to(place).abs() < 1e-3);
        }
    }
}
