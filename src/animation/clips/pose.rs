//! The joints of a figure: where every bone stands, in the clip's own space and in the avatar's.
//!
//! Both use the same rule: a bone's joint sits at its parent's joint plus the offset between them, turned by the parent's turn. The clip's rotations are absolute (they carry the whole chain), so the parent's turn is its rotation times the inverse of its rest rotation; the avatar's rotations are relative to the parent, so they pile up from the hips down.

use std::collections::HashMap;

use bevy::prelude::*;
use riggy::clips::Clip;

use crate::avatar::{Humanoid, HumanoidBone as B};

use super::retarget::{Retargeted, parent};

/// The clip's joints at `frame`, in the clip's own space.
pub fn clip_joints(clip: &Clip, frame: usize) -> HashMap<B, Vec3> {
    let mut joints = HashMap::new();
    for &bone in B::ALL {
        let Some(cb) = clip.bones.get(bone.as_str()) else { continue };
        let at = match parent(bone).and_then(|p| clip.bones.get(p.as_str())) {
            Some(p) => {
                let turn = p.rotations[frame] * p.rest_rotation.inverse();
                joints[&p] + turn * (cb.rest_position - p.rest_position)
            }
            None => cb.rest_position,
        };
        joints.insert(bone, at);
    }
    joints
}

/// The avatar's joints at `frame`, in avatar space, with the clip's rotations `r` applied.
pub fn avatar_joints(h: &Humanoid, r: &Retargeted, frame: usize) -> HashMap<B, Vec3> {
    let rotations: HashMap<B, Quat> = r.bones.iter().map(|(bone, q)| (*bone, q[frame])).collect();
    let mut joints = HashMap::new();
    let mut turns: HashMap<B, Quat> = HashMap::new();
    for &bone in B::ALL {
        let Some(rest) = h.position(bone) else { continue };
        let relative = rotations.get(&bone).copied().unwrap_or(Quat::IDENTITY);
        let (at, turn) = match parent(bone).filter(|p| h.position(*p).is_some()) {
            Some(p) => {
                let above = turns[&p];
                (joints[&p] + above * (rest - h.position(p).unwrap()), above * relative)
            }
            None => (rest, relative),
        };
        joints.insert(bone, at);
        turns.insert(bone, turn);
    }
    joints
}
