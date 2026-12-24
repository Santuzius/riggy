//! Animation clips on humanoid avatars, as the behaviour files say: a turn clip while the avatar turns, talking clips while riggy speaks, now and then an idle clip in silence.
//!
//! A clip blends in and out over its set's `fade` and moves the avatar's bones `intensity` of the way from the pose below it (the base clip, or riggy's own motion) to its own ([`Pose::blend`]); riggy's procedural idle gives way where a clip moves the same bones ([`ClipCover`]), while stance and lip sync stay on top. Sets whose clips are not installed play nothing. The tray switches the behaviour's clips off and on (`Command::Clips`) and plays a single clip on request (`Command::Play`), also while they are off. The behaviour files, the installed clips and their bone maps are polled once a second; a change takes effect at once.

mod balance;
mod behaviour;
mod clearance;
#[cfg(test)]
mod collisions;
#[cfg(test)]
mod joints;
mod retarget;
#[cfg(test)]
mod sticks;

use std::collections::HashMap;
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use bevy::prelude::*;
use rand::Rng;
use rand::seq::IndexedRandom;
use riggy::clips::{self, Clip, ClipFile};

use self::behaviour::{Behaviour, Bones, Playing};
pub use self::retarget::parent as parent_bone;
use self::retarget::{Retargeted, retarget, retarget_with};
use riggy::clips::calibration::Calibration;
use super::stance::Stance;
use crate::avatar::{AvatarSet, Humanoid, HumanoidBone as B};
use crate::config::Config;
use crate::commands::Received;
use crate::speech::Voice;
use riggy::control::Command;

/// Degrees left to turn below which a turn counts as done once the feet stand.
const TURN_DONE: f32 = 3.0;

/// Where the clip rotations go in the frame: before the procedural idle, which adds to them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClipPose;

pub struct ClipsPlugin;

impl Plugin for ClipsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Library>()
            .init_resource::<Requests>()
            .add_systems(Update, (reload, listen, play.in_set(AvatarSet::Pose).in_set(ClipPose)).chain())
            .add_systems(Update, balance::balance.after(AvatarSet::Pose).before(AvatarSet::Express))
            .add_systems(Update, contact.after(AvatarSet::Apply).in_set(Contact));
    }
}

/// Where riggy lands the arms on the body's surface, after the whole pose is built ([`clearance`]).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Contact;

/// Each arm bone's contact correction as last applied, on the avatar root.
#[derive(Component, Default)]
struct Applied(HashMap<B, Quat>);

/// Seconds in which a joint's contact correction follows where it should be by about two thirds: quick enough to keep the arm on the surface, slow enough that it never jumps.
pub(crate) const CONTACT_LAG: f32 = 0.08;

/// Lands every avatar's arms on its body's surface instead of through it (not with `RIGGY_NO_CONTACT=1`, for comparing).
fn contact(mut commands: Commands, time: Res<Time>, library: Res<Library>, mut avatars: Query<(Entity, &Humanoid, Option<&mut Applied>)>, mut transforms: Query<&mut Transform>) {
    if std::env::var_os("RIGGY_NO_CONTACT").is_some() {
        return;
    }
    let follow = 1.0 - (-time.delta_secs() / CONTACT_LAG).exp();
    let Some(clearance) = library.clearance.clone() else { return };
    for (entity, h, applied) in &mut avatars {
        let Some(mut body) = applied else {
            commands.entity(entity).insert(Applied::default());
            continue;
        };
        let rotations: HashMap<B, Quat> = clearance.nodes.keys().filter_map(|&b| Some((b, transforms.get(h.get(b)?.entity).ok()?.rotation))).collect();
        // Each bone's correction, as a turn before its own rotation; bones without one ease back to none.
        let mut wanted: HashMap<B, Quat> = clearance.corrections(&rotations).into_iter().map(|(b, q)| (b, (q * rotations[&b].inverse()).normalize())).collect();
        for &b in body.0.keys() {
            wanted.entry(b).or_insert(Quat::IDENTITY);
        }
        let mut applied = HashMap::new();
        for (b, target) in wanted {
            let now = body.0.get(&b).copied().unwrap_or(Quat::IDENTITY).slerp(target, follow);
            if now.angle_between(Quat::IDENTITY) < 1e-4 && target == Quat::IDENTITY {
                continue;
            }
            if let (Some(pb), Some(&r)) = (h.get(b), rotations.get(&b)) {
                if let Ok(mut t) = transforms.get_mut(pb.entity) {
                    t.rotation = (now * r).normalize();
                }
            }
            applied.insert(b, now);
        }
        body.0 = applied;
    }
}

/// The installed clips and the behaviour, reloaded when a file changes.
#[derive(Resource)]
struct Library {
    clips: Vec<ClipFile>,
    behaviour: Behaviour,
    /// Degrees the avatar's arms hang out at ease (`[idle] arm_angle`), written into new calibrations.
    arm_angle: f32,
    /// The avatar's name, which names its calibration files.
    avatar: String,
    /// The clips (`pack/clip`) approved on the avatar in their pack's calibration: the behaviour plays only these.
    approved: std::collections::HashSet<String>,
    /// Every file read, with its modification time.
    files: Vec<(PathBuf, Option<SystemTime>)>,
    /// Counts the reloads, so avatars drop what they built from older files.
    generation: u32,
    /// The avatar's body, for adapting clips to it and the runtime contact; `None` where it could not be read.
    clearance: Option<Arc<clearance::Clearance>>,
    timer: Timer,
}

impl FromWorld for Library {
    fn from_world(_: &mut World) -> Self {
        Self { clips: Vec::new(), behaviour: Behaviour::default(), arm_angle: 0.0, avatar: String::new(), approved: Default::default(), files: Vec::new(), generation: 0, clearance: None, timer: Timer::from_seconds(1.0, TimerMode::Repeating) }
    }
}

/// The behaviour files, the clip folders and the bone maps, with their modification times.
fn watched_files() -> Vec<(PathBuf, Option<SystemTime>)> {
    let mut files = vec![riggy::files::behaviour_dir(), riggy::files::animations_dir()];
    let list = |dir: &PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    files.extend(list(&riggy::files::behaviour_dir()));
    for pack in list(&riggy::files::animations_dir()) {
        for sub in ["assets", "skeletons", "calibration"] {
            files.push(pack.join(sub));
            files.extend(list(&pack.join(sub)));
        }
    }
    files.sort();
    files.into_iter().map(|f| (f.clone(), crate::config::modified(&f))).collect()
}

fn reload(time: Res<Time>, config: Res<Config>, mut library: ResMut<Library>) {
    let first = library.generation == 0;
    if !library.timer.tick(time.delta()).just_finished() && !first {
        return;
    }
    let files = watched_files();
    let (arm_angle, avatar) = (config.idle.arm_angle, &config.avatar.name);
    if !first && files == library.files && arm_angle == library.arm_angle && *avatar == library.avatar {
        return;
    }
    if first || *avatar != library.avatar || files != library.files {
        library.clearance = match clearance::Clearance::load(&riggy::files::model(avatar)) {
            Ok(c) => Some(Arc::new(c)),
            Err(err) => {
                eprintln!("riggy: the arms are not kept out of the body: {err}");
                None
            }
        };
    }
    library.arm_angle = arm_angle;
    library.avatar = avatar.clone();
    library.files = files;
    library.clips = clips::installed();
    library.approved = library.clips.iter().filter(|c| c.approved(avatar)).map(ClipFile::key).collect();
    library.behaviour = Behaviour::load(&riggy::files::behaviour(), &riggy::files::avatar_behaviour(&config.avatar.name));
    library.generation += 1;
}

/// What the tray asked for: whether the behaviour's clips play, and clips to play once.
#[derive(Resource)]
struct Requests {
    clips_on: bool,
    /// Whether the behaviour also plays clips not approved on the avatar.
    unapproved: bool,
    /// Whether clips move the legs instead of riggy's stance.
    legs: bool,
    play: Vec<String>,
    /// A clip to show frozen, and the second it is frozen at.
    hold: Option<(String, f32)>,
}

impl Default for Requests {
    fn default() -> Self {
        Self { clips_on: true, unapproved: false, legs: false, play: Vec::new(), hold: None }
    }
}

fn listen(mut received: MessageReader<Received>, mut requests: ResMut<Requests>) {
    for Received(command) in received.read() {
        match command {
            Command::Clips(on) => requests.clips_on = *on,
            Command::Unapproved(on) => requests.unapproved = *on,
            Command::ClipLegs(on) => requests.legs = *on,
            Command::Play(name) => requests.play.push(name.clone()),
            Command::Hold { clip, at } => requests.hold = Some((clip.clone(), *at)),
            _ => {}
        }
    }
}

/// What building a clip for an avatar reads from the [`Library`], taken along to the thread that builds it.
struct Source {
    clips: Vec<ClipFile>,
    arm_angle: f32,
    avatar: String,
    clearance: Option<Arc<clearance::Clearance>>,
}

impl Source {
    fn of(library: &Library) -> Self {
        Self { clips: library.clips.clone(), arm_angle: library.arm_angle, avatar: library.avatar.clone(), clearance: library.clearance.clone() }
    }
}

/// Held while a calibration file is read or written, so clips built at the same time do not read one half written.
static CALIBRATING: Mutex<()> = Mutex::new(());

/// The calibration of `file`'s pack for the avatar: the user's file as it is; where there is none, riggy's default, else values measured on the neutral clip that `clip`'s bone map names, written to the file once. `None` where there is neither.
fn calibration(library: &Source, file: &ClipFile, clip: &Clip) -> Option<Calibration> {
    let _calibrating = CALIBRATING.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let path = file.calibration_file(&library.avatar);
    // The user's file, or the default while it cannot be read (riggy reports why and leaves it for the user to fix).
    if path.exists() {
        return file.calibration(&library.avatar);
    }
    let write = |text: &str| {
        if let Err(err) = std::fs::create_dir_all(path.parent().unwrap_or(&path)).and_then(|_| std::fs::write(&path, text)) {
            eprintln!("riggy: {}: {err}", path.display());
        }
    };
    if let Some(text) = riggy::files::default_calibration(&file.pack, &library.avatar) {
        write(&text);
        return file.calibration(&library.avatar);
    }
    // Without a neutral clip, the clip's own mean posture stands in for the actor's (not written to the file).
    let Some(name) = clip.neutral.as_deref() else { return Some(Calibration::of_itself(clip, library.arm_angle)) };
    let found = clips::find(&library.clips, &format!("{}/{name}", file.pack)).or_else(|| clips::find(&library.clips, name));
    let neutral = match found.map(|n| Clip::load(&n.path, &n.skeletons_dir())) {
        Some(Ok(n)) => n,
        Some(Err(err)) => {
            eprintln!("riggy: neutral animation {name}: {err}; {} is calibrated on itself", file.key());
            return Some(Calibration::of_itself(clip, library.arm_angle));
        }
        None => {
            eprintln!("riggy: the neutral animation {name} of {} is not installed; it is calibrated on itself", file.key());
            return Some(Calibration::of_itself(clip, library.arm_angle));
        }
    };
    let measured = Calibration::measure(&neutral, name, library.arm_angle);
    if let Err(err) = measured.save(&path) {
        eprintln!("riggy: {}: {err}", path.display());
    }
    Some(measured)
}

/// Whether `bone` belongs to a leg. Clips leave the legs to the stance, which bends them from the clip's pelvis to where the feet stand, so the feet stay planted and under the body however the actor stood.
pub(crate) fn is_leg(bone: B) -> bool {
    matches!(bone, B::LeftUpperLeg | B::LeftLowerLeg | B::LeftFoot | B::LeftToes | B::RightUpperLeg | B::RightLowerLeg | B::RightFoot | B::RightToes)
}

/// Whether `bone` is an eye or the jaw. Clips leave them to riggy's gaze and lip sync: an actor's eye bones turn about other axes than the avatar's, so copied they look aside.
pub(crate) fn is_face(bone: B) -> bool {
    matches!(bone, B::LeftEye | B::RightEye | B::Jaw)
}

/// How a clip asked for from the tray plays: on the whole body, fully.
const ASKED: Playing = Playing { intensity: 1.0, fade: 0.3, bones: Bones::All };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Talk,
    Idle,
    Turn,
    /// Asked for from the tray: plays to its end, whatever the behaviour says.
    Asked,
}

/// A clip being played on an avatar.
struct Layer {
    kind: Kind,
    clip: Arc<Retargeted>,
    time: f32,
    /// How far it is blended in, 0 to 1.
    weight: f32,
    /// Whether it blends in (true) or out.
    on: bool,
    intensity: f32,
    fade: f32,
    /// A turn clip's turn of the hips about the vertical (radians) handed to the stance when it began to fade out, and the clip's amount then.
    taken: Option<(f32, f32)>,
    /// Shown frozen at `time`, fully, until another clip is asked for (`Command::Hold`).
    held: bool,
}

/// How strongly the clips pose each part of an avatar now, from 0 to 1, on the avatar root: riggy's procedural idle motion of that part gives way by as much, so it does not add to the clip's. The stance, which keeps the feet on the floor, stays.
#[derive(Component, Default, Debug, Clone, Copy)]
pub struct ClipCover {
    /// Hips, spine and chest: breathing and weight shift.
    pub torso: f32,
    /// Neck and head: the head's drift.
    pub head: f32,
    /// Upper and lower arms: the arm pose.
    pub arms: f32,
    /// The clips' turn of the hips (avatar space), from which the stance bends the legs to the feet.
    pub hips: Quat,
    /// How far the clips move the hips (avatar space) where the stance bends the legs; zero while the clips move the legs.
    pub shift: Vec3,
    /// Whether the clips move the legs, so riggy's stance stays out.
    pub legs: bool,
}

/// What an avatar plays, on the avatar root.
#[derive(Component, Default)]
struct Player {
    generation: u32,
    /// Retargeted clips by name, bones and whether with the legs, `None` where a clip could not be read.
    built: HashMap<ClipKey, Option<Arc<Retargeted>>>,
    /// Clips being built on a thread of their own, so the avatar moves on meanwhile.
    building: HashMap<ClipKey, JoinHandle<Option<Arc<Retargeted>>>>,
    /// Clips asked for from the tray, each with the second to hold it at, waiting until they are built.
    asked: Vec<(String, Option<f32>)>,
    layers: Vec<Layer>,
    /// The behaviour's base idle clip, looping under the others.
    base: Option<Base>,
    /// Whether the behaviour may start clips not approved on the avatar.
    unapproved: bool,
    /// Whether the clips are built with their legs.
    legs: bool,
    /// Seconds until the next idle clip.
    idle_wait: Option<f32>,
    last: Option<String>,
}

/// A clip as an avatar plays it: name, bones and whether with the legs.
type ClipKey = (String, Bones, bool);

/// Whether a clip is ready to play.
enum Ready {
    Built(Arc<Retargeted>),
    /// Being built; asked again, it may be ready.
    Building,
    /// Not installed or not readable.
    Missing,
}

/// Whether a clip started.
#[derive(PartialEq, Eq)]
enum Start {
    Started,
    /// Not yet built; it starts when asked again once it is.
    Waiting,
    Missing,
}

/// The clip of `file` retargeted onto `h` and adapted to its body, `None` where it cannot be read.
fn build(library: &Source, file: &ClipFile, bones: Bones, legs: bool, h: &Humanoid) -> Option<Arc<Retargeted>> {
    let started = std::time::Instant::now();
    let clip = match Clip::load(&file.path, &file.skeletons_dir()) {
        Ok(clip) => clip,
        Err(err) => {
            eprintln!("riggy: animation {}: {err}", file.key());
            return None;
        }
    };
    let calibration = calibration(library, file, &clip);
    let include = |b| bones.includes(b) && (legs || !is_leg(b)) && !is_face(b);
    let plain = retarget(&clip, calibration.as_ref(), h, include);
    // Adapted to the avatar's body where the actor's slimmer one let the arms in (`clearance`).
    let swings = library.clearance.as_ref().map(|c| c.swings(h, &plain)).unwrap_or_default();
    if swings.is_empty() {
        info!("animation {} prepared in {:.1} s", file.key(), started.elapsed().as_secs_f32());
        return Some(Arc::new(plain));
    }
    let most = |part: fn(&clearance::Swing) -> f32| swings.iter().flat_map(|s| s.iter()).map(part).fold(0.0, f32::max);
    let adapted = retarget_with(&clip, calibration.as_ref(), h, include, &swings);
    info!("animation {} prepared in {:.1} s, adapted to the avatar's body: arms turned at the shoulder by up to {:.0}°, forearms lowered by up to {:.0} cm", file.key(), started.elapsed().as_secs_f32(), most(|s| s.most()).to_degrees(), most(|s| s.drop) * 100.0);
    Some(Arc::new(adapted))
}

impl Player {
    /// The clip `name` retargeted onto `h`, built once on a thread of its own: [`Ready::Building`] until it is done.
    fn clip(&mut self, library: &Library, name: &str, bones: Bones, legs: bool, h: &Humanoid) -> Ready {
        let key = (name.to_owned(), bones, legs);
        if let Some(thread) = self.building.get(&key) {
            if !thread.is_finished() {
                return Ready::Building;
            }
            // A thread that panicked built nothing.
            let built = self.building.remove(&key).and_then(|thread| thread.join().ok()).flatten();
            self.built.insert(key.clone(), built);
        }
        if let Some(built) = self.built.get(&key) {
            return built.clone().map_or(Ready::Missing, Ready::Built);
        }
        let Some(file) = clips::find(&library.clips, name).cloned() else { return Ready::Missing };
        let (source, h) = (Source::of(library), h.clone());
        self.building.insert(key, std::thread::spawn(move || build(&source, &file, bones, legs, &h)));
        Ready::Building
    }

    /// Starts building the behaviour's clips, so they are ready when it plays them.
    fn prepare(&mut self, library: &Library, h: &Humanoid) {
        let b = &library.behaviour;
        let legs = self.legs;
        let bones = |playing: &Playing| if legs { Bones::All } else { playing.bones };
        let mut wanted: Vec<(&String, Bones)> = b.idle.base.iter().map(|n| (n, Bones::All)).collect();
        wanted.extend(b.talk.clips.iter().map(|n| (n, bones(&b.talk.playing))));
        wanted.extend(b.idle.clips.iter().map(|n| (n, bones(&b.idle.playing))));
        wanted.extend([&b.turn.left, &b.turn.right, &b.turn.around].into_iter().flatten().map(|n| (n, bones(&b.turn.playing))));
        for (name, bones) in wanted {
            if clips::find(&library.clips, name).is_some_and(|c| self.unapproved || library.approved.contains(&c.key())) {
                self.clip(library, name, bones, legs, h);
            }
        }
    }

    /// Starts a random clip of `names` that is installed, another than the last one where there is a choice, and blends the others out over its fade or quicker.
    fn start(&mut self, library: &Library, kind: Kind, names: &[String], playing: &Playing, h: &Humanoid, from_anywhere: bool) -> Start {
        let allowed = |c: &ClipFile| kind == Kind::Asked || self.unapproved || library.approved.contains(&c.key());
        let available: Vec<&String> = names.iter().filter(|n| clips::find(&library.clips, n).is_some_and(allowed)).collect();
        let fresh: Vec<&String> = available.iter().copied().filter(|n| available.len() < 2 || Some(*n) != self.last.as_ref()).collect();
        let mut rng = rand::rng();
        let Some(name) = fresh.choose(&mut rng).map(|n| (*n).clone()) else { return Start::Missing };
        // Where the clips move the legs, every clip plays on the whole body, so the legs and the hips' shift blend with the base clip's.
        let bones = if self.legs { Bones::All } else { playing.bones };
        let clip = match self.clip(library, &name, bones, self.legs, h) {
            Ready::Built(clip) => clip,
            Ready::Building => return Start::Waiting,
            Ready::Missing => return Start::Missing,
        };
        let fade = playing.fade.max(0.05);
        let room = clip.duration() - 2.0 * fade;
        let time = if from_anywhere && room > 1.0 { rng.random_range(0.0..room * 0.8) } else { 0.0 };
        // The clips it replaces fade out no slower than it fades in, so a quick turn is not held back by a slow idle clip.
        for layer in &mut self.layers {
            layer.on = false;
            layer.fade = layer.fade.min(fade);
        }
        self.layers.push(Layer { kind, clip, time, weight: 0.0, on: true, intensity: playing.intensity.clamp(0.0, 1.0), fade, taken: None, held: false });
        self.last = Some(name);
        Start::Started
    }

    /// The clip blending in or playing, if any.
    fn current(&self) -> Option<&Layer> {
        self.layers.iter().rev().find(|l| l.on)
    }

    fn stop(&mut self, kind: Kind) {
        for layer in self.layers.iter_mut().filter(|l| l.kind == kind) {
            layer.on = false;
        }
    }
}

fn play(
    mut commands: Commands,
    time: Res<Time>,
    library: Res<Library>,
    mut requests: ResMut<Requests>,
    voice: Res<Voice>,
    mut avatars: Query<(Entity, &Humanoid, Option<&mut Stance>, Option<&mut Player>, Option<&mut ClipCover>)>,
    mut transforms: Query<&mut Transform>,
) {
    let dt = time.delta_secs();
    // An ask waits for the next frame while there is no avatar to play it on: one sent right after startup arrives before the avatar is loaded.
    if !avatars.iter_mut().any(|(_, _, _, player, _)| player.is_some()) {
        for (entity, _, _, player, _) in &mut avatars {
            if player.is_none() {
                commands.entity(entity).insert((Player::default(), ClipCover::default()));
            }
        }
        return;
    }
    let asked = std::mem::take(&mut requests.play);
    let hold = requests.hold.take();
    for (entity, h, mut stance, player, cover) in &mut avatars {
        let (Some(mut player), Some(mut cover)) = (player, cover) else {
            commands.entity(entity).insert((Player::default(), ClipCover::default()));
            continue;
        };
        if player.generation != library.generation || player.legs != requests.legs {
            let asked = std::mem::take(&mut player.asked);
            *player = Player { generation: library.generation, legs: requests.legs, asked, ..Default::default() };
        }
        player.unapproved = requests.unapproved;
        player.prepare(&library, h);
        player.asked.extend(asked.iter().map(|name| (name.clone(), None)));
        player.asked.extend(hold.iter().map(|(name, at)| (name.clone(), Some(*at))));
        // Each clip asked for starts once it is built, in the order asked.
        while let Some((name, at)) = player.asked.first().cloned() {
            match player.start(&library, Kind::Asked, std::slice::from_ref(&name), &ASKED, h, false) {
                Start::Waiting => break,
                Start::Missing => eprintln!("riggy: no animation {name}"),
                Start::Started => {
                    if let Some(at) = at {
                        player.layers.retain(|l| l.on);
                        if let Some(layer) = player.layers.last_mut() {
                            layer.held = true;
                            layer.weight = 1.0;
                            layer.time = at.clamp(0.0, layer.clip.duration());
                        }
                    }
                }
            }
            player.asked.remove(0);
        }
        let b = &library.behaviour;
        // A clip asked for plays to its end; otherwise the behaviour chooses, unless its clips are off.
        let asked_playing = player.current().is_some_and(|l| l.kind == Kind::Asked);
        if !asked_playing {
            if b.enabled && requests.clips_on {
                choose(&mut player, &library, h, stance.as_deref(), voice.speaking, dt);
            } else {
                player.layers.iter_mut().for_each(|l| l.on = false);
            }
        }

        *cover = ClipCover::default();
        // The clips' pose: the base clip blended in from the rest pose, then each layer, oldest first, blended over the pose below by its amount, bone by bone (rotations by spherical interpolation, the hips' shift linearly). A layer that leaves a bone alone leaves it as below.
        let mut pose = Pose::default();
        let base_wanted = b.enabled && requests.clips_on && !asked_playing;
        update_base(&mut player, &library, h, base_wanted, dt);
        if let Some(base) = &player.base {
            let (rotations, shift) = base.sample();
            pose.blend(&mut cover, &base.clip, rotations, shift, smooth(base.weight));
        }
        let legs_mode = player.legs;
        // Without turn clips the stance turns and steps itself, also while the clips move the legs.
        let turn_clips = [&b.turn.left, &b.turn.right].iter().any(|names| names.iter().any(|n| clips::find(&library.clips, n).is_some()));
        for layer in &mut player.layers {
            if layer.held && layer.on {
                // Frozen: no time passes and it stays fully in until another clip replaces it.
            } else {
                layer.time += dt;
                if layer.time >= layer.clip.duration() - layer.fade {
                    layer.on = false;
                }
            }
            // A stepping turn hands its turn of the hips to the stance as it begins to fade out, so the avatar stays turned; the turn asked for becomes where the clip turned it, so no turn back follows.
            if legs_mode && layer.kind == Kind::Turn && !layer.on && layer.taken.is_none() {
                let a0 = (smooth(layer.weight) * layer.intensity).max(1e-3);
                let hips = layer.clip.sample(layer.time).find(|(b, _)| *b == B::Hips).map(|(_, q)| Quat::IDENTITY.slerp(q, a0));
                let yaw = hips.map_or(0.0, |q| {
                    let f = q * Vec3::Z;
                    f.x.atan2(f.z)
                });
                layer.taken = Some((yaw, a0));
                if let Some(stance) = stance.as_deref_mut() {
                    stance.turn_by(yaw);
                    stance.stay();
                    if let Ok(mut t) = transforms.get_mut(entity) {
                        stance.place(&mut t);
                    }
                }
            }
            let step = dt / layer.fade;
            layer.weight = if layer.on { (layer.weight + step).min(1.0) } else { (layer.weight - step).max(0.0) };
            let amount = smooth(layer.weight) * layer.intensity;
            let rotations: Vec<(B, Quat)> = match layer.taken {
                // The hips' turn the stance took over leaves the clip, which fades out from where it was then.
                Some((yaw, a0)) => layer
                    .clip
                    .sample(layer.time)
                    .map(|(bone, rotation)| if bone == B::Hips { (bone, Quat::from_rotation_y(-yaw) * Quat::IDENTITY.slerp(rotation, a0)) } else { (bone, rotation) })
                    .collect(),
                None => layer.clip.sample(layer.time).collect(),
            };
            pose.blend(&mut cover, &layer.clip, rotations, layer.clip.hips_shift(layer.time), amount);
        }
        // With the clips moving the legs and turn clips installed, the body turns only through them: the stance waits for one, and takes its turn over at its end.
        if let Some(stance) = stance.as_deref_mut() {
            stance.held = legs_mode && turn_clips;
        }
        cover.hips = pose.rotations.get(&B::Hips).copied().unwrap_or_default();
        // The stance poses the legs only while no clip plays: riggy's own idle and turning.
        cover.legs = legs_mode && (player.base.is_some() || !player.layers.is_empty());
        // With the legs from the clips, the hips move as the clips move them and the legs follow; otherwise the stance moves them and bends the legs to the feet.
        cover.shift = if cover.legs { Vec3::ZERO } else { pose.shift };
        if cover.legs {
            h.translate(B::Hips, pose.shift, &mut transforms);
        }
        for (bone, rotation) in pose.rotations {
            h.rotate(bone, rotation, &mut transforms);
        }
        player.layers.retain(|l| l.on || l.weight > 0.0);
    }
}

/// The behaviour's base idle clip, looping.
struct Base {
    name: String,
    clip: Arc<Retargeted>,
    time: f32,
    /// How far it is blended in, 0 to 1.
    weight: f32,
    fade: f32,
}

impl Base {
    /// The clip's rotations and hips shift now; over its last `fade` seconds it blends into its start, where it goes on, so the loop shows no seam.
    fn sample(&self) -> (Vec<(B, Quat)>, Option<Vec3>) {
        let (d, f) = (self.clip.duration(), self.fade.min(self.clip.duration() / 3.0));
        let now: Vec<(B, Quat)> = self.clip.sample(self.time).collect();
        let shift = self.clip.hips_shift(self.time);
        if self.time <= d - f {
            return (now, shift);
        }
        let (k, start) = (smooth((self.time - (d - f)) / f), self.time - (d - f));
        let rotations = now.into_iter().zip(self.clip.sample(start)).map(|((b, q), (_, s))| (b, q.slerp(s, k))).collect();
        (rotations, shift.zip(self.clip.hips_shift(start)).map(|(a, s)| a.lerp(s, k)))
    }
}

/// Blends the base idle clip (`[idle] base`) in while `wanted` and it is installed and allowed on the avatar, out otherwise, and moves it on.
fn update_base(player: &mut Player, library: &Library, h: &Humanoid, wanted: bool, dt: f32) {
    let b = &library.behaviour;
    let name = b.idle.base.as_ref().filter(|_| wanted).and_then(|n| clips::find(&library.clips, n)).filter(|c| player.unapproved || library.approved.contains(&c.key())).map(ClipFile::key);
    if let Some(name) = &name
        && player.base.as_ref().is_none_or(|base| base.name != *name && base.weight <= 0.0)
        && let Ready::Built(clip) = player.clip(library, name, Bones::All, player.legs, h)
    {
        let fade = b.idle.playing.fade.max(0.05);
        player.base = Some(Base { name: name.clone(), clip, time: 0.0, weight: player.base.as_ref().map_or(0.0, |b| b.weight), fade });
    }
    let Some(base) = &mut player.base else { return };
    let on = name.as_ref() == Some(&base.name);
    let step = dt / base.fade;
    base.weight = if on { (base.weight + step).min(1.0) } else { (base.weight - step).max(0.0) };
    base.time += dt;
    let (d, f) = (base.clip.duration(), base.fade.min(base.clip.duration() / 3.0));
    if base.time >= d {
        base.time -= d - f;
    }
    if !on && base.weight <= 0.0 {
        player.base = None;
    }
}

/// Starts and stops clips: a turn before talking, talking before idling.
fn choose(player: &mut Player, library: &Library, h: &Humanoid, stance: Option<&Stance>, speaking: bool, dt: f32) {
    let b = &library.behaviour;
    let current = player.current().map(|l| l.kind);
    let left = stance.map_or(0.0, |s| s.turning().to_degrees());
    let standing = stance.is_none_or(|s| !s.stepping());

    if current == Some(Kind::Turn) {
        if left.abs() < TURN_DONE && standing {
            player.stop(Kind::Turn);
        }
        return;
    }
    if left.abs() > b.turn.min_angle {
        let names = if left.abs() >= b.turn.around_angle && !b.turn.around.is_empty() {
            &b.turn.around
        } else if left > 0.0 {
            &b.turn.left
        } else {
            &b.turn.right
        };
        // Where the clips move the legs, a turn clip steps and turns the whole body.
        let playing = if player.legs { Playing { bones: Bones::All, intensity: 1.0, ..b.turn.playing.clone() } } else { b.turn.playing.clone() };
        if player.start(library, Kind::Turn, names, &playing, h, false) == Start::Started {
            return;
        }
    }

    if speaking {
        if current != Some(Kind::Talk) {
            player.start(library, Kind::Talk, &b.talk.clips, &b.talk.playing, h, true);
        }
        player.idle_wait = None;
        return;
    }
    player.stop(Kind::Talk);

    if current.is_some() {
        return;
    }
    let [lo, hi] = b.idle.pause;
    let (lo, hi) = (lo.max(0.0), hi.max(lo.max(0.0) + 0.01));
    let wait = player.idle_wait.get_or_insert_with(|| rand::rng().random_range(lo..hi));
    *wait -= dt;
    if *wait <= 0.0 {
        player.idle_wait = None;
        player.start(library, Kind::Idle, &b.idle.clips, &b.idle.playing, h, false);
    }
}

/// The clips' pose of an avatar as it is built up, layer by layer.
#[derive(Default)]
struct Pose {
    /// Each bone's rotation, as [`Humanoid::rotate`] applies it; bones no clip moves are missing.
    rotations: HashMap<B, Quat>,
    /// How far the hips move from their rest place (avatar space).
    shift: Vec3,
}

impl Pose {
    /// Blends `clip`'s `rotations` and hips `shift` over the pose by `amount` (0 keeps it, 1 replaces it), and lets riggy's idle motion give way by as much where the clip moves it.
    fn blend(&mut self, cover: &mut ClipCover, clip: &Retargeted, rotations: Vec<(B, Quat)>, shift: Option<Vec3>, amount: f32) {
        if amount <= 0.0 {
            return;
        }
        for (bone, rotation) in rotations {
            let below = self.rotations.entry(bone).or_insert(Quat::IDENTITY);
            *below = below.slerp(rotation, amount);
        }
        if let Some(shift) = shift {
            self.shift = self.shift.lerp(shift, amount);
        }
        let over = |part: &mut f32, bones: &[B]| {
            if clip.moves_any(bones) {
                *part = 1.0 - (1.0 - *part) * (1.0 - amount);
            }
        };
        over(&mut cover.torso, &[B::Hips, B::Spine, B::Chest, B::UpperChest]);
        over(&mut cover.head, &[B::Neck, B::Head]);
        over(&mut cover.arms, &[B::LeftUpperArm, B::RightUpperArm, B::LeftLowerArm, B::RightLowerArm]);
    }
}

fn smooth(x: f32) -> f32 {
    x * x * (3.0 - 2.0 * x)
}
