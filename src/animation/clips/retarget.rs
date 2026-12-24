//! Retargeting: turns a clip's bone rotations into rotations of an avatar's bones, whatever pose either skeleton rests in.
//!
//! Let W(t) be a clip bone's rotation at time t and W₀ its rest rotation. The clip turns the bone by M(t) = W(t)·W₀⁻¹. The avatar's bone rests in another pose; the shortest rotation C that turns the clip bone's rest direction (towards its child) onto the avatar bone's rest direction aligns the two. The avatar bone then turns by D(t) = M(t)·C⁻¹, so it points where the clip bone points; in the clip's rest pose D = C⁻¹ puts the avatar into that pose. Each bone is turned on top of its parent's turn: R(t) = D_parent(t)⁻¹·D(t), which is what [`crate::avatar::Humanoid::rotate`] applies.

use std::collections::HashMap;

use bevy::prelude::*;
use riggy::clips::Clip;
use riggy::clips::calibration::Calibration;

use crate::avatar::{Humanoid, HumanoidBone as B};

/// A clip as rotations of one avatar's bones.
#[derive(Debug)]
pub struct Retargeted {
    pub fps: f32,
    pub frames: usize,
    /// Each bone's rotation per frame, relative to its parent (avatar space).
    pub bones: Vec<(B, Vec<Quat>)>,
    // Read by the off-screen checks (`sticks`).
    #[cfg_attr(not(test), allow(dead_code))]
    /// Whether the trunk keeps the avatar's posture, calibrated on the pack's neutral clip (see [`retarget`]).
    pub calibrated: bool,
    #[cfg_attr(not(test), allow(dead_code))]
    /// Per frame, the swing of the left and right arm about the shoulder that brings the actor's hanging arms to the avatar's natural hang (see [`retarget`]).
    pub arm_swings: Vec<[Quat; 2]>,
    /// Per frame, how far the clip moves the hips from where they stand at rest (avatar space); empty where it leaves them in place.
    pub hips_shifts: Vec<Vec3>,
}

/// The arm, 0 left and 1 right, that `bone` belongs to, from the upper arm down to the fingers.
pub fn arm_of(mut bone: B) -> Option<usize> {
    loop {
        match bone {
            B::LeftUpperArm => return Some(0),
            B::RightUpperArm => return Some(1),
            _ => bone = parent(bone)?,
        }
    }
}

impl Retargeted {
    pub fn duration(&self) -> f32 {
        self.frames.saturating_sub(1) as f32 / self.fps
    }

    /// Whether the clip turns any of `bones`.
    pub fn moves_any(&self, bones: &[B]) -> bool {
        self.bones.iter().any(|(b, _)| bones.contains(b))
    }

    /// The two frames around `time` seconds and how far it lies from the first to the second.
    fn frames_at(&self, time: f32) -> (usize, usize, f32) {
        let at = (time * self.fps).clamp(0.0, self.frames.saturating_sub(1) as f32);
        let (i, f) = (at.floor() as usize, at.fract());
        (i, (i + 1).min(self.frames.saturating_sub(1)), f)
    }

    /// The rotations at `time` seconds, between the two nearest frames.
    pub fn sample(&self, time: f32) -> impl Iterator<Item = (B, Quat)> + '_ {
        let (i, j, f) = self.frames_at(time);
        self.bones.iter().map(move |(bone, q)| (*bone, q[i].slerp(q[j], f)))
    }

    /// The hips' shift at `time` seconds, `None` where the clip leaves the hips in place.
    pub fn hips_shift(&self, time: f32) -> Option<Vec3> {
        let (i, j, f) = self.frames_at(time);
        Some(self.hips_shifts.get(i)?.lerp(*self.hips_shifts.get(j)?, f))
    }
}

/// The humanoid bone a bone hangs from in the VRM 1.0 hierarchy.
pub fn parent(bone: B) -> Option<B> {
    use B::*;
    Some(match bone {
        Hips => return None,
        Spine | LeftUpperLeg | RightUpperLeg => Hips,
        Chest => Spine,
        UpperChest => Chest,
        Neck | LeftShoulder | RightShoulder => UpperChest,
        Head => Neck,
        LeftEye | RightEye | Jaw => Head,
        LeftLowerLeg => LeftUpperLeg,
        LeftFoot => LeftLowerLeg,
        LeftToes => LeftFoot,
        RightLowerLeg => RightUpperLeg,
        RightFoot => RightLowerLeg,
        RightToes => RightFoot,
        LeftUpperArm => LeftShoulder,
        LeftLowerArm => LeftUpperArm,
        LeftHand => LeftLowerArm,
        RightUpperArm => RightShoulder,
        RightLowerArm => RightUpperArm,
        RightHand => RightLowerArm,
        LeftThumbMetacarpal | LeftIndexProximal | LeftMiddleProximal | LeftRingProximal | LeftLittleProximal => LeftHand,
        RightThumbMetacarpal | RightIndexProximal | RightMiddleProximal | RightRingProximal | RightLittleProximal => RightHand,
        LeftThumbProximal => LeftThumbMetacarpal,
        LeftThumbDistal => LeftThumbProximal,
        LeftIndexIntermediate => LeftIndexProximal,
        LeftIndexDistal => LeftIndexIntermediate,
        LeftMiddleIntermediate => LeftMiddleProximal,
        LeftMiddleDistal => LeftMiddleIntermediate,
        LeftRingIntermediate => LeftRingProximal,
        LeftRingDistal => LeftRingIntermediate,
        LeftLittleIntermediate => LeftLittleProximal,
        LeftLittleDistal => LeftLittleIntermediate,
        RightThumbProximal => RightThumbMetacarpal,
        RightThumbDistal => RightThumbProximal,
        RightIndexIntermediate => RightIndexProximal,
        RightIndexDistal => RightIndexIntermediate,
        RightMiddleIntermediate => RightMiddleProximal,
        RightMiddleDistal => RightMiddleIntermediate,
        RightRingIntermediate => RightRingProximal,
        RightRingDistal => RightRingIntermediate,
        RightLittleIntermediate => RightLittleProximal,
        RightLittleDistal => RightLittleIntermediate,
    })
}

/// The child a bone points to: along the spine, the limb or the finger; a hand points to its middle finger. Last bones of a chain have none.
fn chain_child(bone: B) -> Option<B> {
    use B::*;
    match bone {
        Hips => Some(Spine),
        Chest => Some(UpperChest),
        UpperChest => Some(Neck),
        LeftHand => Some(LeftMiddleProximal),
        RightHand => Some(RightMiddleProximal),
        _ => B::ALL.iter().copied().find(|&c| parent(c) == Some(bone) && !matches!(c, LeftEye | RightEye | Jaw)),
    }
}

/// The trunk from the hips up, the shoulders and the legs: they keep the avatar's own posture where the pack names a neutral clip, so the legs stand as the avatar's do (straight, the feet flat or on their toes as it is built).
pub const POSTURE: [B; 16] = [
    B::Hips,
    B::Spine,
    B::Chest,
    B::UpperChest,
    B::Neck,
    B::Head,
    B::LeftShoulder,
    B::RightShoulder,
    B::LeftUpperLeg,
    B::LeftLowerLeg,
    B::LeftFoot,
    B::LeftToes,
    B::RightUpperLeg,
    B::RightLowerLeg,
    B::RightFoot,
    B::RightToes,
];

/// Two bones beside each other that span a bone's width across its axis: the hips' and the legs' between the thighs, the hands' and the arms' and fingers' across the knuckles, the head's between the eyes. Aligning the width too turns each bone about its own axis as the clip's, so a palm faces where the clip's faces.
fn width(bone: B) -> Option<(B, B)> {
    use B::*;
    let side = |left: B, right: B| if bone.as_str().starts_with("left") { left } else { right };
    Some(match bone {
        Hips | Spine | LeftUpperLeg | RightUpperLeg | LeftLowerLeg | RightLowerLeg | LeftFoot | RightFoot | LeftToes | RightToes => (LeftUpperLeg, RightUpperLeg),
        Chest | UpperChest | Neck => (LeftShoulder, RightShoulder),
        Head => (LeftEye, RightEye),
        LeftEye | RightEye | Jaw => return None,
        _ => (side(LeftIndexProximal, RightIndexProximal), side(LeftLittleProximal, RightLittleProximal)),
    })
}

/// The rotation that turns `from` onto `to` and, about it, `from_width` as near onto `to_width` as it goes; only the first where a width is missing or lies along its direction.
fn aligned(from: Vec3, to: Vec3, widths: Option<(Vec3, Vec3)>) -> Quat {
    let arc = Quat::from_rotation_arc(from, to);
    let frame = |d: Vec3, w: Vec3| {
        let z = d.cross(w).normalize_or_zero();
        (z != Vec3::ZERO).then(|| Quat::from_mat3(&Mat3::from_cols(d, z.cross(d), z)))
    };
    match widths.and_then(|(wf, wt)| Some((frame(from, wf)?, frame(to, wt)?))) {
        Some((f, t)) => (t * f.inverse()).normalize(),
        None => arc,
    }
}

/// The clip `clip` as rotations of the bones `include` picks among those that both the avatar `h` and the clip have; `calibration` is the pack's posture calibration for the avatar ([`riggy::clips::calibration`]), without which trunk and arms point where the actor's do.
pub fn retarget(clip: &Clip, calibration: Option<&Calibration>, h: &Humanoid, include: impl Fn(B) -> bool) -> Retargeted {
    retarget_with(clip, calibration, h, include, &[])
}

/// [`retarget`] with each arm turned at the shoulder by `extra` per frame, left and right, out and forward (none where `extra` is empty): how [`super::clearance`] keeps the arms out of the body.
pub fn retarget_with(clip: &Clip, calibration: Option<&Calibration>, h: &Humanoid, include: impl Fn(B) -> bool, extra: &[[super::clearance::Swing; 2]]) -> Retargeted {
    let bones: HashMap<B, &riggy::clips::ClipBone> = clip.bones.iter().filter_map(|(name, bone)| Some((name.parse::<B>().ok()?, bone))).filter(|(b, _)| h.get(*b).is_some()).collect();
    let shared = |b: B| bones.contains_key(&b);
    // The nearest shared bone along a direction, skipping bones one side lacks.
    let nearest = |mut b: Option<B>, step: fn(B) -> Option<B>| {
        while let Some(x) = b {
            if shared(x) {
                return Some(x);
            }
            b = step(x);
        }
        None
    };

    // Rest alignment C of every shared bone, parents first (B::ALL lists them so).
    let mut align: HashMap<B, Quat> = HashMap::new();
    for &b in B::ALL.iter().filter(|&&b| shared(b)) {
        let c = match nearest(chain_child(b), chain_child) {
            Some(tip) => {
                let from = (bones[&tip].rest_position - bones[&b].rest_position).normalize_or_zero();
                let to = (h.position(tip).unwrap() - h.position(b).unwrap()).normalize_or_zero();
                let widths = width(b).filter(|&(l, r)| shared(l) && shared(r)).map(|(l, r)| (bones[&l].rest_position - bones[&r].rest_position, h.position(l).unwrap() - h.position(r).unwrap()));
                if from == Vec3::ZERO || to == Vec3::ZERO { None } else { Some(aligned(from, to, widths)) }
            }
            None => None,
        };
        let inherited = || nearest(parent(b), parent).and_then(|p| align.get(&p).copied()).unwrap_or(Quat::IDENTITY);
        align.insert(b, c.unwrap_or_else(inherited));
    }

    let own_turn = |b: B, f: usize| {
        let bone = bones[&b];
        bone.rotations[f] * bone.rest_rotation.inverse() * align[&b].inverse()
    };
    // Arm roll: aligned to the avatar's rest pose, the actor's upper arm in the neutral clip, G_N = N·C⁻¹, may be rolled about its own axis against how riggy's idle hangs the avatar's arm, I_N: the shortest turn from the arm's rest direction a to G_N·a (the shoulders then face elsewhere). The avatar's upper arm turns by G(t)·G_N⁻¹·I_N, which points it where G(t) does and is I_N in the neutral clip.
    let unroll: HashMap<B, Quat> = [(B::LeftUpperArm, B::LeftLowerArm), (B::RightUpperArm, B::RightLowerArm)]
        .into_iter()
        .filter(|&(u, _)| shared(u))
        .filter_map(|(u, l)| {
            let n = calibration?.actor.posture.get(u.as_str())?.quat();
            let a = (h.position(l)? - h.position(u)?).normalize_or_zero();
            let g = n * align[&u].inverse();
            Some((u, g.inverse() * Quat::from_rotation_arc(a, (g * a).normalize_or_zero())))
        })
        .collect();
    let own_turn = |b: B, f: usize| match unroll.get(&b) {
        Some(&u) => (own_turn(b, f) * u).normalize(),
        None => own_turn(b, f),
    };

    // Posture: the trunk (hips to head) and the shoulders keep the avatar's own posture and moves only as far as the actor leaves theirs. Q(t) = M_parent(t)⁻¹·M(t) is how the clip turns such a bone against its parent; N = N_parent⁻¹·N_bone, from the calibration's mean turns in the neutral clip, is the actor's natural posture. The avatar's bone turns against its parent by E(t) = Q(t)·N⁻¹, which is no turn in the actor's natural posture. Limbs, hanging from the trunk, still point where the clip's point.
    let trunk_parent = |b: B| nearest(parent(b), parent).filter(|p| POSTURE.contains(p));
    let m = |b: B, f: usize| bones[&b].rotations[f] * bones[&b].rest_rotation.inverse();
    let relative = |b: B, f: usize| match trunk_parent(b) {
        Some(p) => m(p, f).inverse() * m(b, f),
        None => m(b, f),
    };
    let natural = |b: B| calibration?.actor.posture.get(b.as_str()).map(|t| t.quat());
    let trunk_posture: HashMap<B, Quat> = POSTURE
        .iter()
        .copied()
        .filter(|&b| shared(b))
        .filter_map(|b| {
            let n = natural(b)?;
            Some((b, match trunk_parent(b) { Some(p) => natural(p)?.inverse() * n, None => n }))
        })
        .collect();
    let trunk_turns: Vec<HashMap<B, Quat>> = (0..clip.frames)
        .map(|f| {
            let mut d: HashMap<B, Quat> = HashMap::new();
            for &b in POSTURE.iter().filter(|b| trunk_posture.contains_key(b)) {
                let e = relative(b, f) * trunk_posture[&b].inverse();
                let above = trunk_parent(b).and_then(|p| d.get(&p).copied()).unwrap_or(Quat::IDENTITY);
                d.insert(b, (above * e).normalize());
            }
            d
        })
        .collect();
    // Arm hang: the actor's arms may hang closer to the body than the avatar's can (wide hips, a coat). The line from shoulder to wrist hangs out from vertical by the calibration's `actor.arm_hang` in the actor's natural posture and by `avatar.arm_hang` on the avatar at ease, as riggy's idle holds its upper arm (the elbow bends forward, so the wrist stays in that plane). Each arm swings out about the shoulder by the difference, in full where the arm hangs straight down and not at all where it is raised to horizontal or above, so gestures keep their shape.
    let arm_line = |side: usize, f: usize| {
        let [upper, lower, hand] = [[B::LeftUpperArm, B::LeftLowerArm, B::LeftHand], [B::RightUpperArm, B::RightLowerArm, B::RightHand]][side];
        let (u, l, w) = (bones.get(&upper)?, bones.get(&lower)?, bones.get(&hand)?);
        let m = |b: &riggy::clips::ClipBone| b.rotations[f] * b.rest_rotation.inverse();
        Some((m(u) * (l.rest_position - u.rest_position) + m(l) * (w.rest_position - l.rest_position)).normalize_or_zero())
    };
    let hang: [Option<f32>; 2] = std::array::from_fn(|side| {
        let c = calibration?;
        Some((c.avatar.arm_hang - c.actor.arm_hang?[side]).to_radians())
    });
    let arm_swings: Vec<[Quat; 2]> = (0..clip.frames)
        .map(|f| {
            std::array::from_fn(|side| {
                let more = extra.get(f).map_or(Default::default(), |e| e[side]);
                let hang = match (hang[side], arm_line(side, f)) {
                    (Some(delta), Some(d)) => delta * (-d.y).max(0.0),
                    _ => 0.0,
                };
                Quat::from_rotation_x(-more.forward) * Quat::from_rotation_z(if side == 0 { 1.0 } else { -1.0 } * (hang + more.out))
            })
        })
        .collect();
    let turn = |b: B, f: usize| {
        let d = trunk_turns[f].get(&b).copied().unwrap_or_else(|| own_turn(b, f));
        match arm_of(b) {
            Some(side) => {
                // The arm moved to where its wrist is shifted (`Swing::shift`): the upper arm turned, and the forearm below it turned further.
                let more = extra.get(f).map_or(Default::default(), |e| e[side]);
                let reach = if matches!(b, B::LeftUpperArm | B::RightUpperArm) { more.upper } else { more.lower * more.upper };
                reach * arm_swings[f][side] * d
            }
            None => d,
        }
    };
    let mut hips_shifts = hips_shifts(clip, calibration, h, include(B::Hips));
    let planted = plant_feet(clip, calibration, h, &mut hips_shifts, |b, f| (shared(b) && include(b)).then(|| turn(b, f)));
    let turn = |b: B, f: usize| match planted.get(f).and_then(|p| p.get(&b)) {
        Some(&fix) => (fix * turn(b, f)).normalize(),
        None => turn(b, f),
    };
    // Hinges: an elbow and a knee bend only one way, the forearm to the front of the upper arm and the shin to the back of the thigh (in the rest pose, a T-pose facing +Z). Retargeted, the upper arm or thigh may be rolled about its own axis against where the bent forearm or shin points (an actor's bone axes differ from the avatar's), so the joint would bend sideways or backwards. Once the joint bends by more than [`HINGE_FROM`], the upper bone rolls about its own axis until the lower one lies in its hinge plane, fully from [`HINGE_FULL`] on; the bones point where they pointed.
    let hinge_roll = |b: B, f: usize| -> Option<(Vec3, f32, f32)> {
        let (child, tip, front) = match b {
            B::LeftUpperArm => (B::LeftLowerArm, B::LeftHand, Vec3::Z),
            B::RightUpperArm => (B::RightLowerArm, B::RightHand, Vec3::Z),
            B::LeftUpperLeg => (B::LeftLowerLeg, B::LeftFoot, Vec3::NEG_Z),
            B::RightUpperLeg => (B::RightLowerLeg, B::RightFoot, Vec3::NEG_Z),
            _ => return None,
        };
        if !(shared(child) && include(child)) {
            return None;
        }
        let a = (h.position(child)? - h.position(b)?).normalize_or_zero();
        let c = (h.position(tip)? - h.position(child)?).normalize_or_zero();
        let front = front.reject_from_normalized(a).normalize_or_zero();
        let (upper, lower) = (turn(b, f), turn(child, f));
        let (u, l) = (upper * a, lower * c);
        let bend = u.angle_between(l).to_degrees();
        let wanted = l.reject_from_normalized(u).normalize_or_zero();
        let now = (upper * front).reject_from_normalized(u).normalize_or_zero();
        if wanted == Vec3::ZERO || now == Vec3::ZERO || front == Vec3::ZERO {
            return Some((u, 0.0, 0.0));
        }
        let share = ((bend - HINGE_FROM) / (HINGE_FULL - HINGE_FROM)).clamp(0.0, 1.0);
        Some((u, now.cross(wanted).dot(u).atan2(now.dot(wanted)), share * share * (3.0 - 2.0 * share)))
    };
    // The roll, as a joint starts to bend, would follow within a frame or two; averaged over [`HINGE_SMOOTH`] it sets in as smoothly as a body rolls its thigh or arm.
    let rolls: HashMap<B, Vec<Quat>> = [B::LeftUpperArm, B::RightUpperArm, B::LeftUpperLeg, B::RightUpperLeg]
        .into_iter()
        .filter_map(|b| {
            let raw: Vec<(Vec3, f32, f32)> = (0..clip.frames).map(|f| hinge_roll(b, f)).collect::<Option<_>>()?;
            let mut angles = Vec::with_capacity(raw.len());
            for &(_, angle, _) in &raw {
                let previous: Option<&f32> = angles.last();
                angles.push(previous.map_or(angle, |&p| p + (angle - p + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI));
            }
            let sigma = (HINGE_SMOOTH * clip.fps).max(1e-3);
            let reach = (3.0 * sigma).ceil() as usize;
            let rolls = (0..raw.len())
                .map(|f| {
                    let near = f.saturating_sub(reach)..(f + reach + 1).min(raw.len());
                    let weight = |k: usize| (-((k as f32 - f as f32) / sigma).powi(2) / 2.0).exp();
                    let angle = near.clone().map(|k| weight(k) * raw[k].2 * angles[k]).sum::<f32>() / near.map(weight).sum::<f32>();
                    Quat::from_axis_angle(raw[f].0, angle)
                })
                .collect();
            Some((b, rolls))
        })
        .collect();
    let turn = |b: B, f: usize| match rolls.get(&b) {
        Some(roll) => (roll[f] * turn(b, f)).normalize(),
        None => turn(b, f),
    };
    let out = B::ALL
        .iter()
        .copied()
        .filter(|&b| shared(b) && include(b))
        .map(|b| {
            let above = nearest(parent(b), parent);
            let rotations = (0..clip.frames)
                .map(|f| {
                    let d = turn(b, f);
                    let r = match above {
                        Some(p) => turn(p, f).inverse() * d,
                        None => d,
                    };
                    r.normalize()
                })
                .collect();
            (b, rotations)
        })
        .collect();
    Retargeted { fps: clip.fps, frames: clip.frames, bones: out, calibrated: !trunk_posture.is_empty(), arm_swings, hips_shifts }
}

/// Degrees an elbow or knee bends from which its upper bone rolls to its hinge, and from which fully (see `retarget_with`). Nearly straight, the bend does not tell the hinge's direction.
const HINGE_FROM: f32 = 10.0;
const HINGE_FULL: f32 = 25.0;
/// Seconds over which an upper bone's roll to its hinge is averaged (the standard deviation of a Gaussian window).
const HINGE_SMOOTH: f32 = 0.15;

/// How far, as a share of the thigh's length, the knee is put out to the thigh's front before it is bent as the clip bends it (see `plant_feet`).
const KNEE_FRONT: f32 = 0.05;

/// The legs: hip joint, knee, ankle.
const LEGS: [[B; 3]; 2] = [[B::LeftUpperLeg, B::LeftLowerLeg, B::LeftFoot], [B::RightUpperLeg, B::RightLowerLeg, B::RightFoot]];

/// Feet: the avatar's legs, posed as the clip's, put the ankles elsewhere than the actor's where the two bodies differ (wider hips, other proportions), so the feet slide as the hips move. Each ankle is moved to where the actor's ankle stands, measured from its place in the actor's natural posture (the calibration's mean turns of hips and legs and its hips shift; the rest pose without one) and scaled to the avatar's legs, from the avatar's ankle at rest. The thigh and the shin turn so the knee stays in the plane the clip bends it in (two-bone inverse kinematics); the foot keeps its angle. Where a leg cannot reach that far, the hips sink until it can. `turn(bone, frame)` is each bone's turn in avatar space as retargeted, `None` for a bone not posed. Per frame, the turns to put before the thighs' and shins'; none where the legs or the hips are not posed.
fn plant_feet(clip: &Clip, calibration: Option<&Calibration>, h: &Humanoid, hips_shifts: &mut [Vec3], turn: impl Fn(B, usize) -> Option<Quat>) -> Vec<HashMap<B, Quat>> {
    let actor = |b: B| clip.bones.get(b.as_str());
    let Some(actor_hips) = actor(B::Hips) else { return Vec::new() };
    let rest = |b: B| actor(b).map(|bone| bone.rest_position);
    let (Some(actor_legs), Some(avatar_legs)) = (leg_length(rest), leg_length(|b| h.position(b))) else { return Vec::new() };
    if hips_shifts.len() != clip.frames || clip.hips_positions.len() != clip.frames || actor_legs <= 0.0 {
        return Vec::new();
    }
    let scale = avatar_legs / actor_legs;
    let natural = |b: B| calibration.and_then(|c| c.actor.posture.get(b.as_str())).map_or(Quat::IDENTITY, |t| t.quat());
    let natural_hips = actor_hips.rest_position + calibration.and_then(|c| c.actor.hips_shift).map_or(Vec3::ZERO, Vec3::from_array);
    // Per leg and frame: the ankle's target and the leg as retargeted, hip joint, knee and ankle, before the hips sink.
    struct Leg {
        target: Vec3,
        hip: Vec3,
        knee: Vec3,
        ankle: Vec3,
        /// The thigh's front, towards which the knee bends.
        front: Vec3,
    }
    let mut legs: Vec<(B, B, f32, f32, Vec<Leg>)> = Vec::new();
    for [hip, knee, ankle] in LEGS {
        let (Some(a_hip), Some(a_knee), Some(a_ankle)) = (actor(hip), actor(knee), actor(ankle)) else { continue };
        let (Some(v_hips), Some(v_hip), Some(v_knee), Some(v_ankle)) = (h.position(B::Hips), h.position(hip), h.position(knee), h.position(ankle)) else { continue };
        // The actor's ankle from the hips down, its hips at `hips` turned by `m(bone)`.
        let actor_ankle = |hips: Vec3, m: &dyn Fn(B) -> Quat| hips + m(B::Hips) * (a_hip.rest_position - actor_hips.rest_position) + m(hip) * (a_knee.rest_position - a_hip.rest_position) + m(knee) * (a_ankle.rest_position - a_knee.rest_position);
        let at_ease = actor_ankle(natural_hips, &natural);
        let mut frames = Vec::with_capacity(clip.frames);
        for f in 0..clip.frames {
            let (Some(d_hips), Some(d_hip), Some(d_knee)) = (turn(B::Hips, f), turn(hip, f), turn(knee, f)) else { break };
            let m = |b: B| clip.bones[b.as_str()].rotations[f] * clip.bones[b.as_str()].rest_rotation.inverse();
            let p_hip = v_hips + hips_shifts[f] + d_hips * (v_hip - v_hips);
            let p_knee = p_hip + d_hip * (v_knee - v_hip);
            frames.push(Leg { target: v_ankle + scale * (actor_ankle(clip.hips_positions[f], &m) - at_ease), hip: p_hip, knee: p_knee, ankle: p_knee + d_knee * (v_ankle - v_knee), front: d_hip * Vec3::Z });
        }
        if frames.len() == clip.frames {
            legs.push((hip, knee, v_hip.distance(v_knee), v_knee.distance(v_ankle), frames));
        }
    }
    let mut out = vec![HashMap::new(); clip.frames];
    for f in 0..clip.frames {
        // How far the hips sink so each leg reaches its target, stretched no further than nearly straight.
        let sink = legs
            .iter()
            .map(|(_, _, thigh, shin, frames)| {
                let (leg, most) = (&frames[f], 0.995 * (thigh + shin));
                let to = leg.target - leg.hip;
                let flat = to.with_y(0.0).length_squared();
                if to.length() <= most || flat >= most * most { 0.0 } else { -to.y - (most * most - flat).sqrt() }
            })
            .fold(0.0f32, f32::max);
        hips_shifts[f].y -= sink;
        for (hip, knee, thigh, shin, frames) in &legs {
            let leg = &frames[f];
            let (p_hip, p_knee, p_ankle) = (leg.hip - Vec3::Y * sink, leg.knee - Vec3::Y * sink, leg.ankle - Vec3::Y * sink);
            let to = leg.target - p_hip;
            let reach = to.length().clamp((thigh - shin).abs() + 1e-4, thigh + shin - 1e-4);
            let along = to.normalize_or_zero();
            // The knee bends to where the clip bends it, but never backwards: the clip's bend without its backward part, plus a small one to the thigh's front ([`KNEE_FRONT`]), so a nearly straight knee bends forward and the bend turns smoothly to the clip's as it grows.
            let bent = (p_knee - p_hip).reject_from_normalized(along);
            let front = leg.front.reject_from_normalized(along).normalize_or_zero();
            let forward = bent.dot(front);
            let side = (bent - forward.min(0.0) * front + KNEE_FRONT * thigh * front).normalize_or_zero();
            if along == Vec3::ZERO || side == Vec3::ZERO {
                continue;
            }
            let x = (thigh * thigh - shin * shin + reach * reach) / (2.0 * reach);
            let new_knee = p_hip + x * along + (thigh * thigh - x * x).max(0.0).sqrt() * side;
            let new_ankle = p_hip + reach * along;
            let upper = Quat::from_rotation_arc((p_knee - p_hip).normalize(), (new_knee - p_hip).normalize());
            let lower = Quat::from_rotation_arc((upper * (p_ankle - p_knee)).normalize(), (new_ankle - new_knee).normalize()) * upper;
            out[f].insert(*hip, upper);
            out[f].insert(*knee, lower);
        }
    }
    if out.iter().all(HashMap::is_empty) { Vec::new() } else { out }
}

/// Length of the left leg from the hip joint over the knee to the ankle, from the joints' places.
fn leg_length(at: impl Fn(B) -> Option<Vec3>) -> Option<f32> {
    let (hip, knee, ankle) = (at(B::LeftUpperLeg)?, at(B::LeftLowerLeg)?, at(B::LeftFoot)?);
    Some(hip.distance(knee) + knee.distance(ankle))
}

/// Hips shift: where the clip moves the hips (`moved`), the avatar's hips move as far from their rest place as the actor's leave their natural place (the rest position moved by the calibration's `actor.hips_shift`), scaled from the actor's leg length to the avatar's. With the legs posed from the clip, the feet then stay where the actor's stand; with riggy's stance, the legs bend to them.
fn hips_shifts(clip: &Clip, calibration: Option<&Calibration>, h: &Humanoid, moved: bool) -> Vec<Vec3> {
    let rest = |b: B| clip.bones.get(b.as_str()).map(|bone| bone.rest_position);
    let (Some(hips), true) = (rest(B::Hips), moved) else { return Vec::new() };
    let (Some(actor), Some(avatar)) = (leg_length(rest), leg_length(|b| h.position(b))) else { return Vec::new() };
    if actor <= 0.0 {
        return Vec::new();
    }
    let natural = hips + calibration.and_then(|c| c.actor.hips_shift).map_or(Vec3::ZERO, Vec3::from_array);
    clip.hips_positions.iter().map(|&p| (p - natural) * (avatar / actor)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::PoseBone;
    use bevy::math::Affine3A;
    use riggy::clips::ClipBone;

    fn humanoid(points: &[(B, Vec3)]) -> Humanoid {
        let mut h = Humanoid::default();
        for &(b, p) in points {
            h.bones.insert(b, PoseBone::new(Entity::PLACEHOLDER, Transform::from_translation(p), Affine3A::IDENTITY));
        }
        h
    }

    #[test]
    fn every_bone_has_a_parent_but_the_hips() {
        assert!(B::ALL.iter().all(|&b| (b == B::Hips) == parent(b).is_none()));
    }

    /// The clip's arm rests hanging down, the avatar's sideways (T-pose). A clip frame that lifts the arm sideways leaves the avatar's arm at rest; the clip's rest frame lowers it.
    #[test]
    fn an_arm_from_an_a_pose_clip_points_where_the_clip_points() {
        let lift = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let bone = |p: Vec3, rotations: Vec<Quat>| ClipBone { rest_position: p, rest_rotation: Quat::IDENTITY, rotations };
        let clip = Clip {
            fps: 30.0,
            frames: 2,
            bones: [
                ("leftUpperArm".to_owned(), bone(Vec3::new(0.2, 1.4, 0.0), vec![Quat::IDENTITY, lift])),
                ("leftLowerArm".to_owned(), bone(Vec3::new(0.2, 1.1, 0.0), vec![Quat::IDENTITY, lift])),
            ]
            .into(),
            neutral: None,
            hips_positions: Vec::new(),
        };
        let h = humanoid(&[(B::LeftUpperArm, Vec3::new(0.2, 1.4, 0.0)), (B::LeftLowerArm, Vec3::new(0.5, 1.4, 0.0))]);
        let r = retarget(&clip, None, &h, |_| true);
        let (b, q) = &r.bones[0];
        assert_eq!(*b, B::LeftUpperArm);
        // Rest frame: the avatar's arm (pointing +X) turns to point down.
        assert!((q[0] * Vec3::X - Vec3::NEG_Y).length() < 1e-5);
        // Lifted frame: back along +X.
        assert!((q[1] * Vec3::X - Vec3::X).length() < 1e-5);
        // The forearm follows its parent without turning against it.
        assert!(r.bones[1].1.iter().all(|q| q.angle_between(Quat::IDENTITY) < 1e-4));
    }

    /// The clip's hand rests palm down, the avatar's palm forward, both pointing +X: the hand turns about its axis too, so the knuckles lie as the clip's.
    #[test]
    fn a_hand_turns_about_its_axis_as_the_clip_s() {
        let c = aligned(Vec3::X, Vec3::X, Some((Vec3::Z, Vec3::Y)));
        assert!((c * Vec3::X - Vec3::X).length() < 1e-5);
        assert!((c * Vec3::Z - Vec3::Y).length() < 1e-5);
        // Without a width only the direction is aligned.
        assert!(aligned(Vec3::X, Vec3::Y, None).angle_between(Quat::from_rotation_arc(Vec3::X, Vec3::Y)) < 1e-3);
    }

    /// Retargets a Mixamo-named mocap clip onto the rest pose of a Motifect skeleton and checks, through the parent chain, that every bone with a child points where the clip's bone points: `cargo test -- --ignored a_real_clip`.
    #[test]
    #[ignore = "reads the user's installed clips"]
    fn a_real_clip_points_the_bones_where_it_points_them() {
        let clips = riggy::clips::installed();
        let load = |name: &str| {
            let file = riggy::clips::find(&clips, name).unwrap();
            Clip::load(&file.path, &file.skeletons_dir()).unwrap()
        };
        let clip = load("07_01_002_talking normal");
        let target = load("idle_neutral");
        let h = humanoid(&target.bones.iter().filter_map(|(n, b)| Some((n.parse::<B>().ok()?, b.rest_position))).collect::<Vec<_>>());
        let r = retarget(&clip, None, &h, |_| true);
        let rotations: HashMap<B, &Vec<Quat>> = r.bones.iter().map(|(b, q)| (*b, q)).collect();
        let mut worst = 0.0f32;
        for f in (0..clip.frames).step_by(37) {
            for (&b, _) in &rotations {
                let Some(tip) = chain_child(b).filter(|t| rotations.contains_key(t)) else { continue };
                // The avatar bone's turn: its own and its ancestors', the outermost applied last.
                let mut world = Quat::IDENTITY;
                let mut x = Some(b);
                while let Some(y) = x {
                    if let Some(q) = rotations.get(&y) {
                        world = q[f] * world;
                    }
                    x = parent(y);
                }
                let avatar = world * (h.position(tip).unwrap() - h.position(b).unwrap()).normalize();
                let cb = &clip.bones[b.as_str()];
                let ct = &clip.bones[tip.as_str()];
                let wanted = cb.rotations[f] * cb.rest_rotation.inverse() * (ct.rest_position - cb.rest_position).normalize();
                worst = worst.max(avatar.angle_between(wanted).to_degrees());
            }
        }
        assert!(worst < 1.0, "a bone points {worst:.2}° away from the clip");
    }
}

