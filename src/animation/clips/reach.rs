//! Hand targets: the avatar's hands go where the clip's hands are relative to the hips, scaled by body height, whatever the lengths of the avatar's arms and the width of its shoulders.
//!
//! Copying bone directions alone puts the hands where the avatar's proportions put them: an avatar with narrower shoulders than the clip's actor holds its hands closer in, into its hips. Per frame, the clip's hand offset from the hips (in the hips' frame) times the ratio of body heights gives the hand's target; a two-bone inverse kinematics (IK) step turns upper arm and forearm so the wrist reaches it, the elbow staying on the side the copied directions put it. The hand keeps the clip's orientation.

use std::collections::HashMap;

use bevy::prelude::*;
use riggy::clips::Clip;

use super::retarget::parent;
use crate::avatar::{Humanoid, HumanoidBone as B};

/// The bones from the hips to each hand.
const ARMS: [[B; 8]; 2] = [
    [B::Hips, B::Spine, B::Chest, B::UpperChest, B::LeftShoulder, B::LeftUpperArm, B::LeftLowerArm, B::LeftHand],
    [B::Hips, B::Spine, B::Chest, B::UpperChest, B::RightShoulder, B::RightUpperArm, B::RightLowerArm, B::RightHand],
];

/// Moves the upper arms, forearms and hands in `bones` (each bone's rotation per frame, relative to its parent) so the wrists reach the clip's hand positions scaled to the avatar; `hips_align` is the rest alignment of the hips (see `retarget`).
pub fn reach_hands(bones: &mut [(B, Vec<Quat>)], clip: &Clip, h: &Humanoid, hips_align: Quat) {
    let (Some(scale), Some(hips)) = (height(h).zip(clip_height(clip)).map(|(a, c)| a / c), h.position(B::Hips)) else { return };
    let index: HashMap<B, usize> = bones.iter().enumerate().map(|(i, (b, _))| (*b, i)).collect();
    for arm in ARMS {
        let [upper, lower, hand] = [arm[5], arm[6], arm[7]];
        let (Some(&iu), Some(&il), Some(&ih)) = (index.get(&upper), index.get(&lower), index.get(&hand)) else { continue };
        let (Some(pu), Some(pl), Some(ph)) = (h.position(upper), h.position(lower), h.position(hand)) else { continue };
        let Some(clip_hand) = clip_offset(clip, &arm) else { continue };
        for f in 0..clip.frames {
            let at = |b: B| bones.get(index.get(&b).copied().unwrap_or(usize::MAX)).map_or(Quat::IDENTITY, |(_, q)| q[f]);
            let world = |b: Option<B>| {
                let (mut q, mut x) = (Quat::IDENTITY, b);
                while let Some(y) = x {
                    q = at(y) * q;
                    x = parent(y);
                }
                q
            };
            // The avatar's shoulder joint and its arm as the copied directions place them.
            let mut shoulder = hips;
            let present: Vec<B> = arm[..6].iter().copied().filter(|&b| h.position(b).is_some()).collect();
            for w in present.windows(2) {
                shoulder += world(Some(w[0])) * (h.position(w[1]).unwrap() - h.position(w[0]).unwrap());
            }
            let above = world(parent(upper));
            let w_upper = above * at(upper);
            let w_lower = w_upper * at(lower);
            let w_hand = w_lower * at(hand);
            let elbow = shoulder + w_upper * (pl - pu);

            // The target: the clip's hand offset from its hips, turned into the avatar's hips frame, scaled.
            let clip_hips = &clip.bones[B::Hips.as_str()];
            let hips_turn = clip_hips.rotations[f] * clip_hips.rest_rotation.inverse();
            let target = hips + world(Some(B::Hips)) * hips_align * hips_turn.inverse() * clip_hand[f] * scale;

            let (a, b) = ((pl - pu).length(), (ph - pl).length());
            let Some((new_elbow, wrist)) = two_bone(shoulder, elbow, target, a, b) else { continue };
            // Turn the upper arm onto the new elbow, carrying the forearm along, then the forearm onto the wrist.
            let swing = Quat::from_rotation_arc((elbow - shoulder).normalize(), (new_elbow - shoulder).normalize());
            let w_upper2 = swing * w_upper;
            let carried = swing * w_lower;
            let w_lower2 = Quat::from_rotation_arc((carried * (ph - pl)).normalize(), (wrist - new_elbow).normalize()) * carried;
            bones[iu].1[f] = (above.inverse() * w_upper2).normalize();
            bones[il].1[f] = (w_upper2.inverse() * w_lower2).normalize();
            bones[ih].1[f] = (w_lower2.inverse() * w_hand).normalize();
        }
    }
}

/// Elbow and wrist positions for a shoulder at `shoulder` reaching `target` with upper arm `a` and forearm `b` long, the elbow on the side of `pole`; the wrist stops short where the target is out of reach.
fn two_bone(shoulder: Vec3, pole: Vec3, target: Vec3, a: f32, b: f32) -> Option<(Vec3, Vec3)> {
    let to = target - shoulder;
    let d = to.length().clamp((a - b).abs() + 1e-4, a + b - 1e-4);
    let dir = to.try_normalize()?;
    let side = (pole - shoulder).reject_from(dir).try_normalize().or_else(|| dir.any_orthonormal_vector().into())?;
    let x = (a * a - b * b + d * d) / (2.0 * d);
    let y = (a * a - x * x).max(0.0).sqrt();
    Some((shoulder + dir * x + side * y, shoulder + dir * d))
}

/// The clip's hand offset from its hips per frame, in the clip's space, along the bones of `arm` that the clip has.
fn clip_offset(clip: &Clip, arm: &[B; 8]) -> Option<Vec<Vec3>> {
    let present: Vec<&riggy::clips::ClipBone> = arm.iter().filter_map(|b| clip.bones.get(b.as_str())).collect();
    if present.len() < 4 || !clip.bones.contains_key(arm[7].as_str()) || !clip.bones.contains_key(B::Hips.as_str()) {
        return None;
    }
    Some(
        (0..clip.frames)
            .map(|f| present.windows(2).map(|w| w[0].rotations[f] * w[0].rest_rotation.inverse() * (w[1].rest_position - w[0].rest_position)).sum())
            .collect(),
    )
}

fn height(h: &Humanoid) -> Option<f32> {
    let top = h.position(B::Head)?.y;
    let foot = h.position(B::LeftFoot)?.y;
    (top > foot).then_some(top - foot)
}

fn clip_height(clip: &Clip) -> Option<f32> {
    let top = clip.bones.get(B::Head.as_str())?.rest_position.y;
    let foot = clip.bones.get(B::LeftFoot.as_str())?.rest_position.y;
    (top > foot).then_some(top - foot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wrist_reaches_a_target_in_reach_and_the_elbow_stays_on_its_side() {
        let (elbow, wrist) = two_bone(Vec3::ZERO, Vec3::new(0.0, -0.3, -0.1), Vec3::new(0.0, -0.4, 0.2), 0.3, 0.3).unwrap();
        assert!((wrist - Vec3::new(0.0, -0.4, 0.2)).length() < 1e-4);
        assert!((elbow.length() - 0.3).abs() < 1e-4 && ((wrist - elbow).length() - 0.3).abs() < 1e-4);
        assert!(elbow.z < 0.0, "{elbow}");
    }
}
