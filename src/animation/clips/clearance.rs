//! Keeps a clip's arms out of the avatar's hips and legs: an actor with narrower hips than the avatar lets the hands hang or rest where the avatar's hips are.
//!
//! The avatar's body parts come from its mesh ([`riggy::clips::body`]). For every frame of a retargeted clip and each arm, the smallest swing out at the shoulder (about the avatar's front axis, as the calibration's arm hang swings it) is found at which the arm's upper arm, forearm and hand go no deeper than [`ALLOWED`] into the hips and legs. The swings are widened by [`RAMP`] on both sides and then averaged over as much, so the arm moves out before the contact and back after it, smoothly, and is out far enough at every colliding frame. The clip is then retargeted again with these swings ([`retarget_with`]).

use std::collections::HashMap;
use std::path::Path;

use bevy::math::Affine3A;
use bevy::prelude::*;
use riggy::clips::body::Body;
use riggy::clips::rig::Rig;

use super::retarget::Retargeted;
use crate::avatar::{Humanoid, HumanoidBone as B};

/// Depth into the hips and legs, in metres, that counts as skin touching skin.
pub const ALLOWED: f32 = 0.01;
/// The largest swing, in radians.
const MOST: f32 = 0.7;
/// Seconds the arm swings out before a contact and back after it.
pub const RAMP: f32 = 0.3;
/// The parts the arms are kept out of.
const OBSTACLES: [&str; 5] = ["hips", "leftUpperLeg", "rightUpperLeg", "leftLowerLeg", "rightLowerLeg"];
const ARMS: [[B; 3]; 2] = [[B::LeftUpperArm, B::LeftLowerArm, B::LeftHand], [B::RightUpperArm, B::RightLowerArm, B::RightHand]];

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

/// An avatar's rig and body, for keeping clips' arms out of it.
pub struct Clearance {
    rig: Rig,
    body: Body,
    rest: Vec<Affine3A>,
    /// Humanoid bone → node in the rig.
    pub nodes: HashMap<B, usize>,
    /// For each arm, the pairs of its parts with the obstacles.
    pairs: [Vec<(usize, usize)>; 2],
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
        let nodes = rig.humanoid.iter().filter_map(|(name, &node)| Some((name.parse::<B>().ok()?, node))).collect();
        let index = |name: &str| body.parts.iter().position(|p| p.name == name);
        let pairs = std::array::from_fn(|side| {
            let arm: Vec<usize> = ARMS[side].iter().filter_map(|b| index(b.as_str())).collect();
            let obstacles: Vec<usize> = OBSTACLES.iter().filter_map(|n| index(n)).collect();
            arm.iter().flat_map(|&a| obstacles.iter().map(move |&o| (a, o))).collect()
        });
        Self { rig, body, rest, nodes, pairs }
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

    /// How deep the arm of `side` goes into the hips and legs at `worlds`, beyond the rest pose, in metres.
    fn depth(&self, worlds: &[Affine3A], side: usize) -> f32 {
        self.body.penetrations(&self.pairs[side], worlds, &self.rest).iter().map(|p| p.depth).fold(0.0, f32::max)
    }

    /// `worlds` with the arm of `side` swung out at the shoulder by `angle` radians about the avatar's front axis.
    fn swung(&self, worlds: &[Affine3A], side: usize, angle: f32) -> Vec<Affine3A> {
        let Some(&shoulder) = self.nodes.get(&ARMS[side][0]) else { return worlds.to_vec() };
        let pivot = Vec3::from(worlds[shoulder].translation);
        let turn = Affine3A::from_translation(pivot) * Affine3A::from_rotation_z(if side == 0 { angle } else { -angle }) * Affine3A::from_translation(-pivot);
        let mut out = worlds.to_vec();
        for b in ARMS[side] {
            if let Some(&n) = self.nodes.get(&b) {
                out[n] = turn * worlds[n];
            }
        }
        out
    }

    /// For each frame of `clip` on `h`, the extra swing of the left and right arm, in radians, that keeps them out of the hips and legs, ramped in and out (see the module documentation). Empty where no frame needs one.
    pub fn swings(&self, h: &Humanoid, clip: &Retargeted) -> Vec<[f32; 2]> {
        let needed: Vec<[f32; 2]> = (0..clip.frames)
            .map(|f| {
                let worlds = self.worlds(h, clip, f);
                std::array::from_fn(|side| {
                    if self.depth(&worlds, side) <= ALLOWED {
                        return 0.0;
                    }
                    if self.depth(&self.swung(&worlds, side, MOST), side) > ALLOWED {
                        return MOST;
                    }
                    let (mut low, mut high) = (0.0, MOST);
                    for _ in 0..8 {
                        let mid = 0.5 * (low + high);
                        if self.depth(&self.swung(&worlds, side, mid), side) > ALLOWED { low = mid } else { high = mid }
                    }
                    high
                })
            })
            .collect();
        if needed.iter().all(|n| n[0] == 0.0 && n[1] == 0.0) {
            return Vec::new();
        }
        let reach = (RAMP * clip.fps).round().max(1.0) as usize;
        let window = |values: &[f32], f: usize| f.saturating_sub(reach)..(f + reach + 1).min(values.len());
        let per_side: [Vec<f32>; 2] = std::array::from_fn(|side| {
            let values: Vec<f32> = needed.iter().map(|n| n[side]).collect();
            let widened: Vec<f32> = (0..values.len()).map(|f| values[window(&values, f)].iter().copied().fold(0.0, f32::max)).collect();
            (0..widened.len())
                .map(|f| {
                    let w = &widened[window(&widened, f)];
                    w.iter().sum::<f32>() / w.len() as f32
                })
                .collect()
        });
        (0..clip.frames).map(|f| [per_side[0][f], per_side[1][f]]).collect()
    }
}
