//! Off-screen check that a posed avatar's joints bend only as a human body's can: knees and elbows forwards like hinges, not backwards or sideways; wrists and ankles within their ranges. Each joint's turn is measured against the rest pose (VRM's T-pose: the figure faces +Z, arms along X with the palms down, legs straight down, feet forward), in the rest pose's axes, so a figure built with bent knees or on its toes counts that as its neutral.
//!
//! The limits lie somewhat beyond the ranges a body usually reaches, so only what looks wrong is reported.

use std::collections::HashMap;

use bevy::math::Affine3A;
use bevy::prelude::*;

use crate::avatar::HumanoidBone as B;

/// Degrees a knee or elbow may bend backwards and sideways.
const HINGE_BACK: f32 = 5.0;
const HINGE_SIDE: f32 = 20.0;
/// Degrees a wrist may bend towards the palm, towards the back of the hand, sideways, and twist against the forearm.
const WRIST_FLEX: f32 = 90.0;
const WRIST_EXTEND: f32 = 80.0;
const WRIST_SIDE: f32 = 40.0;
const WRIST_TWIST: f32 = 90.0;
/// Degrees an ankle may lift the toes, lower them, and turn the foot sideways, beyond its rest pose.
const ANKLE_UP: f32 = 30.0;
const ANKLE_DOWN: f32 = 45.0;
const ANKLE_SIDE: f32 = 30.0;

/// The rotation of a node from its rest pose to `worlds`, in avatar space.
fn turn(worlds: &[Affine3A], rest: &[Affine3A], node: usize) -> Quat {
    let rot = |a: &Affine3A| a.to_scale_rotation_translation().1;
    (rot(&worlds[node]) * rot(&rest[node]).inverse()).normalize()
}

/// Signed degrees from `from` to `to` about `axis` (both taken across it).
fn about(from: Vec3, to: Vec3, axis: Vec3) -> f32 {
    let (a, b) = (from.reject_from_normalized(axis), to.reject_from_normalized(axis));
    a.cross(b).dot(axis).atan2(a.dot(b)).to_degrees()
}

/// For one posed frame, each joint limit it goes beyond and by how many degrees, e.g. `"left knee bends backwards"`.
pub fn beyond_limits(worlds: &[Affine3A], rest: &[Affine3A], nodes: &HashMap<B, usize>) -> Vec<(String, f32)> {
    limits_of(|b| Some(turn(worlds, rest, *nodes.get(&b)?)), |b| nodes.get(&b).map(|&n| Vec3::from(rest[n].translation)))
}

/// [`beyond_limits`] of a figure whose bones turn by `turn(bone)` from their rest pose, in which they stand at `at(bone)`.
pub fn limits_of(turn: impl Fn(B) -> Option<Quat>, at: impl Fn(B) -> Option<Vec3>) -> Vec<(String, f32)> {
    let mut out = Vec::new();
    let mut over = |what: String, by: f32| {
        if by > 0.0 {
            out.push((what, by));
        }
    };
    // The child's turn against its parent's, applied to the child's rest direction: where it points now, in the parent's rest axes.
    let relative = |parent: B, child: B| Some(turn(parent)?.inverse() * turn(child)?);
    for (side, name) in [(0usize, "left"), (1, "right")] {
        let pick = |l: B, r: B| if side == 0 { l } else { r };
        // Knees and elbows: hinges bending to the front of the leg (the shin goes back) and of the arm (the forearm goes forward).
        for (joint, parent, child, tip, front) in [
            ("knee", pick(B::LeftUpperLeg, B::RightUpperLeg), pick(B::LeftLowerLeg, B::RightLowerLeg), pick(B::LeftFoot, B::RightFoot), Vec3::NEG_Z),
            ("elbow", pick(B::LeftUpperArm, B::RightUpperArm), pick(B::LeftLowerArm, B::RightLowerArm), pick(B::LeftHand, B::RightHand), Vec3::Z),
        ] {
            let (Some(q), Some(a), Some(b)) = (relative(parent, child), at(child), at(tip)) else { continue };
            let d0 = (b - a).normalize_or_zero();
            let hinge = d0.cross(front).normalize_or_zero();
            if hinge == Vec3::ZERO {
                continue;
            }
            let d = q * d0;
            // Bend towards the front, positive; sideways, out of the plane the hinge allows.
            let bend = about(d0, d, hinge);
            let sideways = d.dot(hinge).clamp(-1.0, 1.0).asin().to_degrees().abs();
            over(format!("{name} {joint} bends backwards"), -bend - HINGE_BACK);
            over(format!("{name} {joint} bends sideways"), sideways - HINGE_SIDE);
        }
        // Wrist: the palm's side from the thumb (palm down at rest).
        let (forearm, hand, middle, thumb) = (pick(B::LeftLowerArm, B::RightLowerArm), pick(B::LeftHand, B::RightHand), pick(B::LeftMiddleProximal, B::RightMiddleProximal), pick(B::LeftThumbProximal, B::RightThumbProximal));
        if let (Some(q), Some(w), Some(m), Some(t)) = (relative(forearm, hand), at(hand), at(middle), at(thumb)) {
            let d0 = (m - w).normalize_or_zero();
            let thumb_side = (t - w).reject_from_normalized(d0).normalize_or_zero();
            let palm = if side == 0 { d0.cross(thumb_side) } else { thumb_side.cross(d0) };
            let d = q * d0;
            // Flexion turns the hand towards the palm, about the axis across the knuckles.
            let flex = about(d0, d, d0.cross(palm).normalize_or_zero());
            let sideways = about(d0, d, palm).abs();
            // Twist: the turn about the hand's own axis once its direction is undone.
            let twist = (Quat::from_rotation_arc(d, d0) * q).to_axis_angle().1.to_degrees();
            over(format!("{name} wrist bends towards the palm"), flex - WRIST_FLEX);
            over(format!("{name} wrist bends backwards"), -flex - WRIST_EXTEND);
            over(format!("{name} wrist bends sideways"), sideways - WRIST_SIDE);
            over(format!("{name} wrist twists"), twist.min(360.0 - twist) - WRIST_TWIST);
        }
        // Ankle: the foot's direction to the toes, lifted (toes up) or lowered about the axis across the shin, and turned sideways.
        let (shin, foot, toes) = (pick(B::LeftLowerLeg, B::RightLowerLeg), pick(B::LeftFoot, B::RightFoot), pick(B::LeftToes, B::RightToes));
        if let (Some(q), Some(a), Some(t)) = (relative(shin, foot), at(foot), at(toes)) {
            let d0 = (t - a).normalize_or_zero();
            let d = q * d0;
            let up = about(d0, d, Vec3::NEG_X);
            // Sideways: out of the plane the foot lifts and lowers in (measured so, a foot standing on its toes, pointing nearly down, does not count a small turn as a large one).
            let sideways = (d.dot(Vec3::X).clamp(-1.0, 1.0).asin() - d0.dot(Vec3::X).clamp(-1.0, 1.0).asin()).to_degrees().abs();
            over(format!("{name} ankle lifts the toes"), up - ANKLE_UP);
            over(format!("{name} ankle lowers the toes"), -up - ANKLE_DOWN);
            over(format!("{name} ankle turns the foot sideways"), sideways - ANKLE_SIDE);
        }
    }
    out
}
