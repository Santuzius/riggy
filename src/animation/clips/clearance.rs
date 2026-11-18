//! Contact: the arms do not pass through the body. An actor with narrower hips or a slimmer trunk than the avatar lets the hands rest and the upper arms press where the avatar's body is; riggy lets them land on its surface instead.
//!
//! The avatar's body parts come from its mesh ([`riggy::clips::body`]). Every frame, after the whole pose is built (clips, riggy's own motion, the stance), each arm's parts (upper arm, forearm, hand, fingers) are checked against the rest of the body. Where a point of the arm lies behind the body's surface, the joint just above it turns just far enough to bring it back onto the surface, along the surface's outward direction there: a touching finger bends at its own joint, a hand at the wrist, each by up to about 20°, and the shoulder turns the whole arm for the rest and for the forearm and upper arm. Only the motion into the body is taken away, so a finger or hand slides over the surface. A few rounds settle a second point a turn pushed in. The correction grows from nothing as the arm reaches the surface, so it needs no looking ahead: while a clip pushes inwards, the hand slides along the body, and it lifts off as the clip moves away.

use std::collections::HashMap;
use std::path::Path;

use bevy::math::Affine3A;
use bevy::prelude::*;
use riggy::clips::body::Body;
use riggy::clips::rig::Rig;

use crate::avatar::HumanoidBone as B;

/// Depth into the body, in metres, that counts as skin touching skin.
pub const ALLOWED: f32 = 0.005;
/// Turns per arm and frame, and the largest of each, in radians.
const ROUNDS: usize = 6;
const MOST: f32 = 0.35;
/// How far a finger joint and the wrist may give way at a contact before the shoulder takes the rest, in radians (about 20°).
const FINGER: f32 = 0.35;
const WRIST: f32 = 0.35;
const ARMS: [B; 2] = [B::LeftUpperArm, B::RightUpperArm];
const HANDS: [B; 2] = [B::LeftHand, B::RightHand];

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
        Self { rig, body, rest, nodes, pairs, arm_nodes, bones }
    }

    /// Every node's world transform with the humanoid bones' local rotations `rotations`.
    pub fn worlds_of(&self, rotations: &HashMap<B, Quat>) -> Vec<Affine3A> {
        self.rig.worlds(&rotations.iter().filter_map(|(b, &q)| Some((*self.nodes.get(b)?, q))).collect())
    }

    /// Lands the arms on the body's surface in `worlds` (see the module documentation) and returns how far each arm was turned in all, in radians.
    pub fn resolve(&self, worlds: &mut [Affine3A]) -> [f32; 2] {
        std::array::from_fn(|side| {
            let mut turned = 0.0;
            let Some(&upper) = self.nodes.get(&ARMS[side]) else { return turned };
            let hand = self.nodes.get(&HANDS[side]).copied();
            // What each joint may still give way this frame.
            let mut left: HashMap<usize, f32> = HashMap::new();
            for _ in 0..ROUNDS {
                let Some(worst) = self.body.penetrations(&self.pairs[side], worlds, &self.rest).into_iter().max_by(|a, b| a.depth.total_cmp(&b.depth)) else { break };
                if worst.depth <= ALLOWED {
                    break;
                }
                let normal = worst.normal.normalize_or_zero();
                // The joint just above the contact gives way first: a finger's own joint, then the wrist, then the shoulder.
                let touching = self.body.parts[worst.point].node;
                let finger = self.bones.get(&touching).is_some_and(|b| is_finger(*b)).then_some(touching);
                let joints = [finger.map(|f| (f, FINGER)), hand.filter(|_| touching != upper && self.below(touching, hand.unwrap())).map(|h| (h, WRIST)), Some((upper, MOST * ROUNDS as f32))];
                // A finger only curls or stretches: about the hand's width, from the little finger to the index finger.
                let width = {
                    let at = |b: B| self.nodes.get(&b).map(|&n| Vec3::from(worlds[n].translation));
                    let [index, little] = [[B::LeftIndexProximal, B::LeftLittleProximal], [B::RightIndexProximal, B::RightLittleProximal]][side];
                    at(index).zip(at(little)).map(|(i, l)| (i - l).normalize_or_zero())
                };
                let Some((joint, angle, axis)) = joints.into_iter().flatten().find_map(|(joint, budget)| {
                    let room = *left.entry(joint).or_insert(budget);
                    let pivot = Vec3::from(worlds[joint].translation);
                    let mut across = (worst.at - pivot).cross(normal);
                    if Some(joint) == finger {
                        let w = width?;
                        across = w * across.dot(w);
                    }
                    // A turn at the joint moves the point along the normal by |lever × normal| per radian.
                    (room > 1e-3 && across.length() > 1e-4).then(|| (joint, (worst.depth / across.length()).min(room).min(MOST), across.normalize()))
                }) else {
                    break;
                };
                *left.get_mut(&joint).unwrap() -= angle;
                let pivot = Vec3::from(worlds[joint].translation);
                let about = Affine3A::from_translation(pivot) * Affine3A::from_quat(Quat::from_axis_angle(axis, angle)) * Affine3A::from_translation(-pivot);
                for &n in self.arm_nodes[side].iter().filter(|&&n| self.below(n, joint)) {
                    worlds[n] = about * worlds[n];
                }
                turned += angle;
            }
            turned
        })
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
