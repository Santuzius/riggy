//! Contact: the arms do not pass through the body. An actor with narrower hips or a slimmer trunk than the avatar lets the hands rest and the upper arms press where the avatar's body is; riggy lets them land on its surface instead.
//!
//! The avatar's body parts come from its mesh ([`riggy::clips::body`]). Every frame, after the whole pose is built (clips, riggy's own motion, the stance), each arm's parts (upper arm, forearm, hand, fingers) are checked against the rest of the body. Where a point of the arm lies behind the body's surface, the joint just above it turns just far enough to bring it back onto the surface, along the surface's outward direction there: a touching finger bends at its own joint, a hand at the wrist, each by up to about 20°, and the shoulder turns the whole arm for the rest and for the forearm and upper arm. Only the motion into the body is taken away, so a finger or hand slides over the surface. A few rounds settle a second point a turn pushed in. The correction grows from nothing as the arm reaches the surface, so it needs no looking ahead: while a clip pushes inwards, the hand slides along the body, and it lifts off as the clip moves away.

use std::collections::HashMap;
use std::path::Path;

use bevy::math::{Affine3A, Mat3};
use bevy::prelude::*;
use riggy::clips::body::Body;
use riggy::clips::rig::Rig;

use super::retarget::Retargeted;
use crate::avatar::{Humanoid, HumanoidBone as B};

/// Depth, in metres, that the arm may keep: the skin's give. Pushes start from it, so they grow from nothing. An upper arm resting against the body squashes more, and lifting it by a turn at the shoulder close by would swing the whole arm far.
const SKIN: f32 = 0.002;
const UPPER_ARM_SKIN: f32 = 0.012;
/// Keeps a joint's turn small where its contacts barely tell which way to turn (metres squared, about a 1 cm lever).
const STIFF: f32 = 1e-3;
/// Turns per arm and frame, and the largest of each, in radians.
const ROUNDS: usize = 3;
const MOST: f32 = 0.35;
/// How far a finger joint and the wrist may give way at a contact before the shoulder takes the rest, in radians (about 20°).
const FINGER: f32 = 0.35;
const WRIST: f32 = 0.35;
const ARMS: [B; 2] = [B::LeftUpperArm, B::RightUpperArm];
/// The adaptation of a clip: depth into the hips and legs (and of the upper arm into the trunk's side) left to the runtime contact, in metres; the largest swing, in radians; and the seconds it moves out before such a contact and back after it.
pub const ADAPT_ALLOWED: f32 = 0.01;
const ADAPT_MOST: f32 = 0.7;
/// The largest turn forward at the shoulders, in radians (about 35°).
const FORWARD_MOST: f32 = 0.6;
/// How far folded forearms may move down and forward to come out of the trunk in front, in metres; the steps the drop is tried in; and what a centimetre down costs against one forward when choosing (the arms stay as near the clip's as they can).
const DROP_MOST: f32 = 0.16;
const DROP_STEPS: usize = 8;
const AHEAD_MOST: f32 = 0.08;
const DROP_COST: f32 = 2.0;
/// Depth, in metres, a lowered forearm may keep in the trunk: lowered, a folded forearm rests against the trunk's side by the elbow, as folded arms do.
const LOWER_ALLOWED: f32 = 0.02;
const RAMP: f32 = 0.3;
/// The parts a clip is adapted to keep the arms out of, and those only the upper arm is kept out of by a swing to the side (a hand or forearm in front of the trunk is a gesture a swing to the side would spoil; the arms turn forward instead).
const OBSTACLES: [&str; 5] = ["hips", "leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg"];
const FLANKS: [&str; 3] = ["spine", "chest", "upperChest"];
const HANDS: [B; 2] = [B::LeftHand, B::RightHand];

/// How an arm moves to adapt a clip to the avatar's body ([`Clearance::swings`]): turned at the shoulder out to the side and forward, in radians (the turn forward applied after the one out); then its forearm moved down by `drop` and forward by `ahead`, in metres ([`Clearance::reached`]), by `upper`, the turn of the upper arm at the shoulder, and `lower`, the further turn of the forearm and hand at the elbow (avatar space).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Swing {
    pub out: f32,
    pub forward: f32,
    pub drop: f32,
    pub ahead: f32,
    pub upper: Quat,
    pub lower: Quat,
}

impl Swing {
    /// The larger of the two turns.
    pub fn most(self) -> f32 {
        self.out.max(self.forward)
    }
}

/// The rig of the avatar file `path`: a VRM's own, or a GLB's with riggy's mapping file of the same name.
pub fn load_rig(path: &Path) -> Result<Rig, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("{}: {err}", path.display()))?;
    if path.extension().is_some_and(|e| e == "vrm") {
        return Rig::from_vrm(&bytes);
    }
    let name = path.file_stem().and_then(|s| s.to_str()).ok_or("a model file without a name")?;
    let mapping_path = riggy::files::data_dir().join("avatars").join(format!("{name}.toml"));
    let text = std::fs::read_to_string(&mapping_path).map_err(|err| format!("{}: {err}", mapping_path.display()))?;
    let mapping: crate::avatar::glb::Mapping = toml::from_str(&text).map_err(|err| format!("{}: {err}", mapping_path.display()))?;
    let rest = mapping.rest.iter().map(|(n, d)| (n.clone(), Vec3::from(d.rotate))).collect();
    Rig::from_glb(&bytes, &mapping.humanoid, mapping.scale, &rest)
}

/// Height, in metres, above the lowest point of the feet at rest up to which a foot's vertex counts to its sole.
const SOLE: f32 = 0.005;

/// Each foot's vertices within [`SOLE`] of the lowest point of both feet at rest, in the foot's frame.
fn soles(body: &Body, rest: &[Affine3A], nodes: &HashMap<B, usize>) -> Vec<(B, Vec<Vec3>)> {
    let feet: Vec<(B, &riggy::clips::body::Part)> = [B::LeftFoot, B::RightFoot].into_iter().filter_map(|b| { let node = *nodes.get(&b)?; Some((b, body.parts.iter().find(|p| p.node == node)?)) }).collect();
    let frame = |part: &riggy::clips::body::Part| riggy::clips::body::rigid(rest[part.node]);
    let lowest = feet.iter().flat_map(|(_, part)| part.vertices().map(|q| frame(part).transform_point3(q).y)).fold(f32::MAX, f32::min);
    feet.iter().map(|&(b, part)| (b, part.vertices().filter(|&q| frame(part).transform_point3(q).y < lowest + SOLE).collect())).collect()
}

/// Humanoid bone → node in `rig`.
fn nodes_of(rig: &Rig) -> HashMap<B, usize> {
    rig.humanoid.iter().filter_map(|(name, &node)| Some((name.parse::<B>().ok()?, node))).collect()
}

/// An avatar's rig and body, for keeping the arms out of it.
pub struct Clearance {
    rig: Rig,
    body: Body,
    rest: Vec<Affine3A>,
    /// Humanoid bone → node in the rig.
    pub nodes: HashMap<B, usize>,
    /// For each arm, the pairs of one of its parts with a part outside both arms.
    pairs: [Vec<(usize, usize)>; 2],
    /// For each arm, every node from the upper arm down.
    arm_nodes: [Vec<usize>; 2],
    /// Node → humanoid bone.
    bones: HashMap<usize, B>,
    /// For each arm, the pairs a clip is adapted for by a swing to the side: its parts with the hips and legs, its upper arm with the trunk's side.
    adapt: [Vec<(usize, usize)>; 2],
    /// For each arm, the pairs a clip is adapted for by a turn forward: its forearm, hand and fingers with the trunk.
    front: [Vec<(usize, usize)>; 2],
    /// For each arm, the pairs of its forearm with the trunk and the hips: lowering folded arms clears these, and leaves a hand resting on the other arm by the body's side to the runtime contact.
    forearm: [Vec<(usize, usize)>; 2],
    /// Each foot's sole: its vertices on the floor at rest, in the foot's frame (metres, without scale).
    pub soles: Vec<(B, Vec<Vec3>)>,
}

impl Clearance {
    /// The clearance of the avatar file `path`.
    pub fn load(path: &Path) -> Result<Self, String> {
        let rig = load_rig(path)?;
        let body = Body::new(&std::fs::read(path).map_err(|err| err.to_string())?, &rig)?;
        Ok(Self::new(rig, body))
    }

    pub fn new(rig: Rig, body: Body) -> Self {
        let rest = rig.worlds(&HashMap::new());
        let nodes = nodes_of(&rig);
        let below = |node: usize, top: usize| {
            let mut n = Some(node);
            while let Some(x) = n {
                if x == top {
                    return true;
                }
                n = rig.parents[x];
            }
            false
        };
        let arm_nodes: [Vec<usize>; 2] = std::array::from_fn(|side| nodes.get(&ARMS[side]).map_or(Vec::new(), |&top| (0..rig.parents.len()).filter(|&n| below(n, top)).collect()));
        let in_arm = |part: usize, side: usize| arm_nodes[side].contains(&body.parts[part].node);
        let all = body.pairs();
        let pairs = std::array::from_fn(|side| {
            all.iter()
                .filter_map(|&(a, b)| {
                    let outside = |x: usize| !in_arm(x, 0) && !in_arm(x, 1);
                    if in_arm(a, side) && outside(b) {
                        Some((a, b))
                    } else if in_arm(b, side) && outside(a) {
                        Some((b, a))
                    } else {
                        None
                    }
                })
                .collect()
        });
        let bones = nodes.iter().map(|(&b, &n)| (n, b)).collect();
        let index = |name: &str| body.parts.iter().position(|p| p.name == name);
        let adapt = std::array::from_fn(|side: usize| {
            let arm: Vec<usize> = (0..body.parts.len()).filter(|&i| in_arm(i, side)).collect();
            let upper = nodes.get(&ARMS[side]).and_then(|&n| body.parts.iter().position(|p| p.node == n));
            let mut pairs: Vec<(usize, usize)> = arm.iter().flat_map(|&a| OBSTACLES.iter().filter_map(|n| index(n)).map(move |o| (a, o))).collect();
            pairs.extend(upper.into_iter().flat_map(|u| FLANKS.iter().filter_map(|n| index(n)).map(move |f| (u, f))));
            pairs
        });
        let front: [Vec<(usize, usize)>; 2] = std::array::from_fn(|side: usize| {
            let upper = nodes.get(&ARMS[side]).and_then(|&n| body.parts.iter().position(|p| p.node == n));
            let below: Vec<usize> = (0..body.parts.len()).filter(|&i| in_arm(i, side) && Some(i) != upper).collect();
            below.iter().flat_map(|&a| FLANKS.iter().filter_map(|n| index(n)).map(move |f| (a, f))).collect()
        });
        let forearm = std::array::from_fn(|side: usize| {
            let node = nodes.get(&[B::LeftLowerArm, B::RightLowerArm][side]).copied();
            let part = body.parts.iter().position(|p| Some(p.node) == node);
            part.into_iter().flat_map(|a| FLANKS.iter().chain(["hips"].iter()).filter_map(|n| index(n)).map(move |o| (a, o))).collect()
        });
        let soles = soles(&body, &rest, &nodes);
        Self { rig, body, rest, nodes, pairs, arm_nodes, bones, adapt, front, forearm, soles }
    }

    /// Rest position of a humanoid bone, in metres.
    pub fn rest_position(&self, b: B) -> Option<Vec3> {
        self.nodes.get(&b).map(|&n| self.rest[n].translation.into())
    }

    /// Every node's world transform at `frame` of `clip` on `h`, played fully.
    pub fn worlds(&self, h: &Humanoid, clip: &Retargeted, frame: usize) -> Vec<Affine3A> {
        let time = frame as f32 / clip.fps;
        let rotations: HashMap<usize, Quat> = clip
            .sample(time)
            .filter_map(|(b, r)| {
                let node = *self.nodes.get(&b)?;
                Some((node, h.get(b)?.local_rotation(r) * self.rig.locals[node].rotation))
            })
            .collect();
        self.rig.worlds(&rotations)
    }

    /// How deep the arm of `side` goes into `pairs` at `worlds`, beyond the rest pose, in metres.
    fn depth(&self, pairs: &[(usize, usize)], worlds: &[Affine3A]) -> f32 {
        self.body.penetrations(pairs, worlds, &self.rest).iter().map(|p| p.depth).fold(0.0, f32::max)
    }

    /// `worlds` with the arm of `side` turned at the shoulder by `turn` (avatar space).
    fn turned(&self, worlds: &[Affine3A], side: usize, turn: Quat) -> Vec<Affine3A> {
        let Some(&shoulder) = self.nodes.get(&ARMS[side]) else { return worlds.to_vec() };
        let pivot = Vec3::from(worlds[shoulder].translation);
        let turn = Affine3A::from_translation(pivot) * Affine3A::from_quat(turn) * Affine3A::from_translation(-pivot);
        let mut out = worlds.to_vec();
        for &n in &self.arm_nodes[side] {
            out[n] = turn * worlds[n];
        }
        out
    }

    /// `worlds` with the forearm of `side` moved by `shift` (avatar space, metres; down and forward): the elbow goes as far down and forward and, where the upper arm's length asks for it, out to the side, as a folded arm's elbow does when it drops to the waist; the forearm keeps its slope and turns about the vertical towards the wrist moved by `shift`, so the elbow bends as far as the dropped upper arm asks for; the hand and fingers follow it. Also the turns of the upper arm and of the forearm after it.
    fn reached(&self, worlds: &[Affine3A], side: usize, shift: Vec3) -> (Vec<Affine3A>, Quat, Quat) {
        let unchanged = || (worlds.to_vec(), Quat::IDENTITY, Quat::IDENTITY);
        let (Some(&s), Some(&e), Some(&w)) = (self.nodes.get(&ARMS[side]), self.nodes.get(&[B::LeftLowerArm, B::RightLowerArm][side]), self.nodes.get(&HANDS[side])) else { return unchanged() };
        if shift == Vec3::ZERO {
            return unchanged();
        }
        let at = |n: usize| Vec3::from(worlds[n].translation);
        let (shoulder, elbow, wrist) = (at(s), at(e), at(w));
        let length = shoulder.distance(elbow);
        // Where the elbow goes, from the shoulder: down and forward by `shift`, then out or in until it is the upper arm's length from the shoulder (straight down at most).
        let to = elbow + shift - shoulder;
        let outward = if side == 0 { 1.0 } else { -1.0 };
        let level = length * length - to.y * to.y;
        let to = if level <= 0.0 {
            Vec3::NEG_Y * length
        } else if level >= to.z * to.z {
            Vec3::new(outward * (level - to.z * to.z).sqrt(), to.y, to.z)
        } else {
            Vec3::new(0.0, to.y, to.z.signum() * level.sqrt())
        };
        let turn_upper = Quat::from_rotation_arc((elbow - shoulder).normalize_or_zero(), to.normalize_or_zero());
        let new_elbow = shoulder + to;
        // The forearm keeps its slope, so the elbow bends as far as the upper arm now hangs (folded arms stay level), and turns about the vertical towards the moved wrist.
        let slope = (wrist - elbow).normalize_or_zero().y;
        let across = (wrist + shift - new_elbow).with_y(0.0).normalize_or_zero();
        let toward = across * (1.0 - slope * slope).max(0.0).sqrt() + Vec3::Y * slope;
        let turn_lower = if toward == Vec3::ZERO { Quat::IDENTITY } else { Quat::from_rotation_arc((turn_upper * (wrist - elbow)).normalize_or_zero(), toward) };
        let about = |pivot: Vec3, turn: Quat| Affine3A::from_translation(pivot) * Affine3A::from_quat(turn) * Affine3A::from_translation(-pivot);
        let (first, second) = (about(shoulder, turn_upper), about(new_elbow, turn_lower));
        let mut out = worlds.to_vec();
        for &n in &self.arm_nodes[side] {
            out[n] = if self.below(n, e) { second * first * worlds[n] } else { first * worlds[n] };
        }
        (out, turn_upper, turn_lower)
    }

    /// The move of the forearms ([`Clearance::reached`]), the same for each arm of `sides`, down by up to [`DROP_MOST`] and forward by up to [`AHEAD_MOST`], that brings their forearms out of the trunk to within [`LOWER_ALLOWED`] and costs least (a centimetre down [`DROP_COST`] of one forward); `None` where none does. Arms folded before a fuller chest so come to lie under it. `near`, the drop step chosen in the frame before, is tried first with its neighbours: a clip moves little from frame to frame.
    fn lowered(&self, worlds: &[Affine3A], sides: &[usize], near: Option<usize>) -> Option<(Vec3, usize)> {
        let depth = |shift: Vec3| sides.iter().map(|&side| self.depth(&self.forearm[side], &self.reached(worlds, side, shift).0)).fold(0.0, f32::max);
        let within = |steps: std::ops::RangeInclusive<usize>| {
            let mut best: Option<(f32, Vec3, usize)> = None;
            for step in steps {
                let drop = DROP_MOST * step as f32 / DROP_STEPS as f32;
                let shift = |ahead: f32| Vec3::new(0.0, -drop, ahead);
                if depth(shift(AHEAD_MOST)) > LOWER_ALLOWED {
                    continue;
                }
                let (mut low, mut high) = (0.0, AHEAD_MOST);
                if depth(shift(0.0)) <= LOWER_ALLOWED {
                    high = 0.0;
                } else {
                    for _ in 0..5 {
                        let mid = 0.5 * (low + high);
                        if depth(shift(mid)) > LOWER_ALLOWED { low = mid } else { high = mid }
                    }
                }
                let cost = high + DROP_COST * drop;
                if best.is_none_or(|(c, _, _)| cost < c) {
                    best = Some((cost, shift(high), step));
                }
            }
            best.map(|(_, shift, step)| (shift, step))
        };
        near.and_then(|n| within(n.saturating_sub(1)..=(n + 1).min(DROP_STEPS))).or_else(|| within(0..=DROP_STEPS))
    }

    /// The smallest angle up to `most` at which `depth(angle)` is within [`ADAPT_ALLOWED`]: 0 where it already is, and also where no angle up to `most` brings it there (the turn would not help, and the runtime contact does what it can).
    fn least(depth: impl Fn(f32) -> f32, most: f32) -> f32 {
        if depth(0.0) <= ADAPT_ALLOWED || depth(most) > ADAPT_ALLOWED {
            return 0.0;
        }
        let (mut low, mut high) = (0.0, most);
        for _ in 0..8 {
            let mid = 0.5 * (low + high);
            if depth(mid) > ADAPT_ALLOWED { low = mid } else { high = mid }
        }
        high
    }

    /// Adapts a clip to the avatar's body where the actor's slimmer body let the arms in: for each frame of `clip` on `h`, how far each arm turns at the shoulder.
    ///
    /// - Forward, where forearm, hand or fingers go into the trunk (arms folded or a hand on the chest in front of a fuller chest or belly): the arm turns forward just far enough, both arms by the same angle where both need it, so arms that hold each other keep their hold (both turn about the one line through the shoulders).
    /// - Out to the side, then, where hands, forearms and fingers go into the hips and legs, or the upper arm into the trunk's side.
    ///
    /// A turn is taken only where it clears the contact within its largest angle. The turns are widened by [`RAMP`] on both sides and averaged over as much, so the arm moves smoothly before such a contact and back after it, far enough at every frame. Empty where no frame needs one. The runtime contact ([`Clearance::resolve`]) handles what is left.
    pub fn swings(&self, h: &Humanoid, clip: &Retargeted) -> Vec<[Swing; 2]> {
        let forward = |angle: f32| Quat::from_rotation_x(-angle);
        let out = |side: usize, angle: f32| Quat::from_rotation_z(if side == 0 { angle } else { -angle });
        let mut near: [Option<usize>; 2] = [None; 2];
        let needed: Vec<[Swing; 2]> = (0..clip.frames)
            .map(|f| {
                let worlds = self.worlds(h, clip, f);
                // Forearms, hands or fingers in the trunk in front: first lowered (both arms alike where both are in), else turned forward.
                let inside: Vec<usize> = (0..2).filter(|&side| self.depth(&self.forearm[side], &worlds) > ADAPT_ALLOWED).collect();
                let mut shifts = [Vec3::ZERO; 2];
                let mut steps: [Option<usize>; 2] = [None; 2];
                if inside.len() == 2 {
                    if let Some((shift, step)) = self.lowered(&worlds, &inside, near[0].or(near[1])) {
                        (shifts, steps) = ([shift; 2], [Some(step); 2]);
                    }
                }
                for &side in &inside {
                    if steps[side].is_none() {
                        if let Some((shift, step)) = self.lowered(&worlds, &[side], near[side]) {
                            (shifts[side], steps[side]) = (shift, Some(step));
                        }
                    }
                }
                near = steps;
                let moved: [Vec<Affine3A>; 2] = std::array::from_fn(|side| self.reached(&worlds, side, shifts[side]).0);
                let mut ahead: [f32; 2] = std::array::from_fn(|side| if steps[side].is_some() { 0.0 } else { Self::least(|a| self.depth(&self.front[side], &self.turned(&worlds, side, forward(a))), FORWARD_MOST) });
                if ahead[0] > 0.0 && ahead[1] > 0.0 {
                    ahead = [ahead[0].max(ahead[1]); 2];
                }
                std::array::from_fn(|side| {
                    let worlds = self.turned(&moved[side], side, forward(ahead[side]));
                    let aside = Self::least(|a| self.depth(&self.adapt[side], &self.turned(&worlds, side, out(side, a))), ADAPT_MOST);
                    Swing { out: aside, forward: ahead[side], drop: -shifts[side].y, ahead: shifts[side].z, ..Default::default() }
                })
            })
            .collect();
        if needed.iter().all(|n| n.iter().all(|s| *s == Swing::default())) {
            return Vec::new();
        }
        let reach = (RAMP * clip.fps).round().max(1.0) as usize;
        let window = |len: usize, f: usize| f.saturating_sub(reach)..(f + reach + 1).min(len);
        let smoothed = |values: Vec<f32>| -> Vec<f32> {
            let widened: Vec<f32> = (0..values.len()).map(|f| values[window(values.len(), f)].iter().copied().fold(0.0, f32::max)).collect();
            (0..widened.len())
                .map(|f| {
                    let w = &widened[window(widened.len(), f)];
                    w.iter().sum::<f32>() / w.len() as f32
                })
                .collect()
        };
        let per_side: [[Vec<f32>; 4]; 2] = std::array::from_fn(|side| [|s: &Swing| s.out, |s: &Swing| s.forward, |s: &Swing| s.drop, |s: &Swing| s.ahead].map(|part| smoothed(needed.iter().map(|n| part(&n[side])).collect())));
        (0..clip.frames)
            .map(|f| {
                let worlds = self.worlds(h, clip, f);
                std::array::from_fn(|side| {
                    let [out, forward, drop, ahead] = std::array::from_fn(|k| per_side[side][k][f]);
                    // The arm turned as the retargeting turns it, then moved to the shifted wrist.
                    let turned = self.turned(&worlds, side, Quat::from_rotation_x(-forward) * Quat::from_rotation_z(if side == 0 { out } else { -out }));
                    let (_, upper, lower) = self.reached(&turned, side, Vec3::new(0.0, -drop, ahead));
                    Swing { out, forward, drop, ahead, upper, lower }
                })
            })
            .collect()
    }

    /// Every node's world transform with the humanoid bones' local rotations `rotations`.
    pub fn worlds_of(&self, rotations: &HashMap<B, Quat>) -> Vec<Affine3A> {
        self.rig.worlds(&rotations.iter().filter_map(|(b, &q)| Some((*self.nodes.get(b)?, q))).collect())
    }

    /// Lands the arms on the body's surface in `worlds` (see the module documentation) and returns how far each arm's joints were turned in all, in radians.
    pub fn resolve(&self, worlds: &mut [Affine3A]) -> [f32; 2] {
        std::array::from_fn(|side| {
            let mut turned = 0.0;
            let Some(&upper) = self.nodes.get(&ARMS[side]) else { return turned };
            let hand = self.nodes.get(&HANDS[side]).copied();
            let width = {
                let at = |b: B| self.nodes.get(&b).map(|&n| Vec3::from(worlds[n].translation));
                let [index, little] = [[B::LeftIndexProximal, B::LeftLittleProximal], [B::RightIndexProximal, B::RightLittleProximal]][side];
                at(index).zip(at(little)).map(|(i, l)| (i - l).normalize_or_zero())
            };
            // What each joint may still give way this frame.
            let mut left: HashMap<usize, f32> = HashMap::new();
            for _ in 0..ROUNDS {
                // Every point of the arm in the body: its part's node, position, way out and depth.
                let mut contacts: Vec<(usize, Vec3, Vec3, f32)> = self.pairs[side]
                    .iter()
                    .flat_map(|&(a, b)| self.body.pushes(a, b, worlds, &self.rest).into_iter().map(move |(at, out, depth)| (self.body.parts[a].node, at, out, depth)))
                    .collect();
                // Depth beyond the give.
                for c in &mut contacts {
                    c.3 -= if c.0 == upper { UPPER_ARM_SKIN } else { SKIN };
                }
                if contacts.iter().all(|c| c.3 <= 0.0) {
                    break;
                }
                // The joints that give way, nearest to the contacts first: each touching finger's own joint, the wrist, the shoulder.
                let mut joints: Vec<(usize, f32, Option<Vec3>)> = Vec::new();
                for c in &contacts {
                    if self.bones.get(&c.0).is_some_and(|b| is_finger(*b)) && !joints.iter().any(|j| j.0 == c.0) {
                        joints.push((c.0, FINGER, Some(width.unwrap_or(Vec3::ZERO))));
                    }
                }
                joints.extend(hand.map(|h| (h, WRIST, None)));
                joints.push((upper, MOST * ROUNDS as f32, None));
                for (joint, budget, only) in joints {
                    let room = *left.entry(joint).or_insert(budget);
                    let pivot = Vec3::from(worlds[joint].translation);
                    // The turn ω (axis times angle) that best lifts every contact below the joint by its depth: a turn moves a point at lever r along its way out n by ω·(r × n).
                    let (mut a, mut b) = (Mat3::from_diagonal(Vec3::splat(STIFF)), Vec3::ZERO);
                    for c in contacts.iter().filter(|c| self.below(c.0, joint)) {
                        let mut j = (c.1 - pivot).cross(c.2);
                        if let Some(w) = only {
                            j = w * j.dot(w);
                        }
                        a += Mat3::from_cols(j * j.x, j * j.y, j * j.z);
                        b += j * c.3.max(0.0);
                    }
                    if b == Vec3::ZERO {
                        continue;
                    }
                    let mut omega = a.inverse() * b;
                    if let Some(w) = only {
                        omega = w * omega.dot(w);
                    }
                    // The shoulder swings the arm but does not twist it about its own length.
                    if joint == upper {
                        if let Some(&lower) = self.nodes.get(&[B::LeftLowerArm, B::RightLowerArm][side]) {
                            let along = (Vec3::from(worlds[lower].translation) - pivot).normalize_or_zero();
                            omega -= along * omega.dot(along);
                        }
                    }
                    let angle = omega.length();
                    if angle < 1e-5 || room <= 0.0 {
                        continue;
                    }
                    let angle = angle.min(room).min(MOST);
                    *left.get_mut(&joint).unwrap() -= angle;
                    turned += angle;
                    let turn = Quat::from_axis_angle(omega.normalize(), angle);
                    let about = Affine3A::from_translation(pivot) * Affine3A::from_quat(turn) * Affine3A::from_translation(-pivot);
                    for &n in self.arm_nodes[side].iter().filter(|&&n| self.below(n, joint)) {
                        worlds[n] = about * worlds[n];
                    }
                    // The contacts move with the turn; how far out they came is taken off their depth.
                    for c in contacts.iter_mut().filter(|c| self.below(c.0, joint)) {
                        let moved = about.transform_point3(c.1);
                        c.3 -= (moved - c.1).dot(c.2);
                        c.1 = moved;
                    }
                }
            }
            turned
        })
    }

    /// For checking: the arm contacts deeper than half a centimetre in `worlds`, with their surface directions.
    #[cfg(test)]
    pub fn contacts(&self, worlds: &[Affine3A]) -> String {
        (0..2)
            .flat_map(|side| self.body.penetrations(&self.pairs[side], worlds, &self.rest))
            .filter(|p| p.depth > 0.005)
            .map(|p| format!("{:.1} cm {} into {} n=({:.2},{:.2},{:.2})", p.depth * 100.0, self.body.parts[p.point].name, self.body.parts[p.shape].name, p.normal.x, p.normal.y, p.normal.z))
            .collect::<Vec<_>>()
            .join("; ")
    }

    /// Whether `node` is `top` or hangs below it.
    fn below(&self, node: usize, top: usize) -> bool {
        let mut n = Some(node);
        while let Some(x) = n {
            if x == top {
                return true;
            }
            n = self.rig.parents[x];
        }
        false
    }

    /// For the humanoid bones' local rotations `rotations`, the corrected local rotation of each arm bone that [`Clearance::resolve`] turned.
    pub fn corrections(&self, rotations: &HashMap<B, Quat>) -> Vec<(B, Quat)> {
        let mut worlds = self.worlds_of(rotations);
        let turned = self.resolve(&mut worlds);
        let rotation = |a: &Affine3A| a.to_scale_rotation_translation().1;
        (0..2)
            .filter(|&side| turned[side] > 0.0)
            .flat_map(|side| self.arm_nodes[side].iter().copied())
            .filter_map(|node| {
                let &b = self.bones.get(&node)?;
                let parent = self.rig.parents[node].map_or(Quat::IDENTITY, |p| rotation(&worlds[p]));
                let local = (parent.inverse() * rotation(&worlds[node])).normalize();
                let was = rotations.get(&b).copied().unwrap_or(self.rig.locals[node].rotation);
                (local.angle_between(was) > 1e-4).then_some((b, local))
            })
            .collect()
    }
}

/// Whether `b` is a finger bone.
fn is_finger(b: B) -> bool {
    let name = b.as_str();
    ["Thumb", "Index", "Middle", "Ring", "Little"].iter().any(|f| name.contains(f))
}
