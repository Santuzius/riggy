//! Keeps the hands of a clip off the hips: the actor of a clip may hold the arms closer to the body than an avatar with wider hips can.

use std::collections::HashMap;

use bevy::prelude::*;

use super::retarget::parent;
use crate::avatar::{Humanoid, HumanoidBone as B};

/// Swings each upper arm whose hand hangs below the chest out about the figure's forward axis until the hand is at least `reach` times half the distance between the hip joints from the body's middle; `pose` holds every bone's rotation (avatar space, relative to its parent) and gets the upper arms' change.
pub fn clear_hips(h: &Humanoid, pose: &mut HashMap<B, Quat>, reach: f32) {
    let (Some(left_leg), Some(right_leg)) = (h.position(B::LeftUpperLeg), h.position(B::RightUpperLeg)) else { return };
    let middle = (left_leg.x + right_leg.x) / 2.0;
    let half = (left_leg.x - right_leg.x).abs() / 2.0 * reach;
    let Some(waist) = h.position(B::Chest).or(h.position(B::Spine)).map(|p| p.y) else { return };
    for (upper, lower, hand, side) in [(B::LeftUpperArm, B::LeftLowerArm, B::LeftHand, 1.0), (B::RightUpperArm, B::RightLowerArm, B::RightHand, -1.0)] {
        let (Some(shoulder), Some(elbow), Some(wrist)) = (h.position(upper), h.position(lower), h.position(hand)) else { continue };
        let above = world(pose, parent(upper));
        let arm = above * pose.get(&upper).copied().unwrap_or_default();
        let forearm = arm * pose.get(&lower).copied().unwrap_or_default();
        let reach_out = arm * (elbow - shoulder) + forearm * (wrist - elbow);
        // Only a hand down by the hips, below the chest joint; one held up in front of the body (arms crossed) is left alone.
        if shoulder.y + reach_out.y > waist {
            continue;
        }
        // Out to the side and down, mirrored for the right arm: the hand should be `half` out from the middle.
        let (x, y) = (side * reach_out.x, reach_out.y);
        let wanted = half - side * (shoulder.x - middle);
        if x >= wanted {
            continue;
        }
        let length = x.hypot(y);
        if length < 1e-6 {
            continue;
        }
        // Turning (x, y) by θ about +Z (mirrored) gives x' = length·cos(θ + α), α its angle; the smallest θ reaching `wanted`.
        let alpha = y.atan2(x);
        let theta = -(wanted / length).clamp(-1.0, 1.0).acos() - alpha;
        if theta <= 0.0 {
            continue;
        }
        let out = Quat::from_rotation_z(side * theta);
        pose.insert(upper, above.inverse() * out * above * pose.get(&upper).copied().unwrap_or_default());
    }
}

/// The avatar-space turn of `bone` from all rotations in `pose` along its chain.
fn world(pose: &HashMap<B, Quat>, mut bone: Option<B>) -> Quat {
    let mut q = Quat::IDENTITY;
    while let Some(b) = bone {
        q = pose.get(&b).copied().unwrap_or_default() * q;
        bone = parent(b);
    }
    q
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::PoseBone;
    use bevy::math::Affine3A;

    #[test]
    fn a_hand_inside_the_hips_swings_out_to_them() {
        let mut h = Humanoid::default();
        for (b, p) in [(B::LeftUpperLeg, Vec3::new(0.1, 0.9, 0.0)), (B::RightUpperLeg, Vec3::new(-0.1, 0.9, 0.0)), (B::LeftUpperArm, Vec3::new(0.15, 1.4, 0.0)), (B::LeftLowerArm, Vec3::new(0.15, 1.1, 0.0)), (B::LeftHand, Vec3::new(0.15, 0.85, 0.0))] {
            h.bones.insert(b, PoseBone::new(Entity::PLACEHOLDER, Transform::from_translation(p), Affine3A::IDENTITY));
        }
        h.bones.insert(B::Chest, PoseBone::new(Entity::PLACEHOLDER, Transform::from_translation(Vec3::new(0.0, 1.15, 0.0)), Affine3A::IDENTITY));
        // The arm hangs straight down, its hand 0.15 out; the hips reach 0.2.
        let mut pose = HashMap::new();
        clear_hips(&h, &mut pose, 2.0);
        let q = pose[&B::LeftUpperArm];
        let hand = Vec3::new(0.15, 1.4, 0.0) + q * Vec3::new(0.0, -0.55, 0.0);
        assert!((hand.x - 0.2).abs() < 1e-4, "{hand}");
        // A hand already outside is left alone.
        let mut pose = HashMap::new();
        clear_hips(&h, &mut pose, 1.0);
        assert!(pose.is_empty());
        // A hand raised across the chest is left alone.
        let mut pose = HashMap::from([(B::LeftUpperArm, Quat::from_rotation_x(-1.2))]);
        clear_hips(&h, &mut pose, 2.0);
        assert_eq!(pose[&B::LeftUpperArm], Quat::from_rotation_x(-1.2));
    }
}
