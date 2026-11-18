//! Off-screen collision report of a clip on an avatar: poses the avatar as `play` does, with the pack's calibration for the avatar, and lists where body parts go into each other ([`riggy::clips::body`]).
//!
//! `RIGGY_CLIP=idle_neutral RIGGY_VRM=~/.local/share/riggy/models/cyborg_girl.glb cargo test --bin riggy -- --ignored collision_report --nocapture`

use std::collections::HashMap;
use std::path::Path;

use bevy::math::Affine3A;
use bevy::prelude::*;
use riggy::clips::Calibration;
use riggy::clips::body::Body;
use riggy::clips::rig::Rig;

use super::retarget::{Retargeted, retarget};
use super::sticks::{humanoid, load_clip, load_rig};
use super::{is_face, is_leg};
use crate::avatar::{Humanoid, HumanoidBone as B};

/// Depths below this, in metres, are skin brushing skin, not a collision.
pub const TOLERANCE: f32 = 0.01;

/// The clip whose collisions on an avatar count as acceptable: the user judged it almost right on both avatars.
pub const REFERENCE: &str = "motifect_locomotion_complete_v1_0_fbx/idle_neutral";

/// Every node's world transform at `frame` with the clip applied fully.
pub fn pose_worlds(rig: &Rig, h: &Humanoid, nodes: &HashMap<B, usize>, clip: &Retargeted, frame: usize) -> Vec<Affine3A> {
    let time = frame as f32 / clip.fps;
    let rotations: HashMap<usize, Quat> = clip.sample(time).map(|(b, r)| (nodes[&b], h.get(b).unwrap().local_rotation(r) * rig.locals[nodes[&b]].rotation)).collect();
    rig.worlds(&rotations)
}

/// One pair of parts that collides somewhere in the clip.
#[derive(Debug, Clone)]
pub struct Collision {
    pub parts: (String, String),
    /// The largest depth, in metres, and the frame it occurs in.
    pub depth: f32,
    pub frame: usize,
    /// Which part's point went into which part's shape at the deepest frame.
    pub into: String,
    /// Frame ranges where the depth exceeds [`TOLERANCE`].
    pub ranges: Vec<(usize, usize)>,
}

/// Whether the clips move the legs, as with the legs switch on (`clip_legs`): the user's setting, or `RIGGY_LEGS=0`/`1`. Off, the legs stay in the rest pose, where riggy's stance would bend them.
pub fn clip_legs() -> bool {
    match std::env::var("RIGGY_LEGS") {
        Ok(v) => v != "0",
        Err(_) => riggy::settings::Settings::load().clip_legs,
    }
}

/// The pack's calibration of the clip `name` for the avatar file `avatar`, as the tray reads it: the user's file, else the default.
pub fn pack_calibration(name: &str, avatar: &str) -> Option<Calibration> {
    let stem = Path::new(avatar).file_stem().unwrap().to_str().unwrap().to_string();
    let clips = riggy::clips::installed();
    riggy::clips::find(&clips, name).unwrap().calibration(&stem)
}

/// The clip `name` on the avatar file `avatar`, played as the tray plays it: the pack's calibration for the avatar (the user's file, else the default), else none.
pub fn collisions(name: &str, avatar: &str) -> (Vec<Collision>, usize, f32) {
    collisions_with(name, avatar, pack_calibration(name, avatar).as_ref())
}

/// The clip `name` on the avatar file `avatar` with `calibration`.
pub fn collisions_with(name: &str, avatar: &str, calibration: Option<&Calibration>) -> (Vec<Collision>, usize, f32) {
    let rig = load_rig(avatar);
    let path = avatar.replacen('~', &std::env::var("HOME").unwrap(), 1);
    let body = Body::new(&std::fs::read(&path).unwrap(), &rig).unwrap();
    let clip = load_clip(name);
    let (h, nodes) = humanoid(&rig);
    let legs = clip_legs();
    let r = retarget(&clip, calibration, &h, |b| (legs || !is_leg(b)) && !is_face(b));

    let rest = rig.worlds(&HashMap::new());
    let pairs = body.pairs();
    let mut depths: Vec<Vec<(f32, String)>> = vec![Vec::new(); pairs.len()];
    for f in 0..clip.frames {
        let worlds = pose_worlds(&rig, &h, &nodes, &r, f);
        for (i, p) in body.penetrations(&pairs, &worlds, &rest).into_iter().enumerate() {
            depths[i].push((p.depth, format!("{} into {} ({:.0} % down {})", body.parts[p.point].name, body.parts[p.shape].name, p.along * 100.0, body.parts[p.point].name)));
        }
    }
    let mut out = Vec::new();
    for (i, &(a, b)) in pairs.iter().enumerate() {
        let (frame, (depth, into)) = depths[i].iter().enumerate().max_by(|x, y| x.1.0.total_cmp(&y.1.0)).map(|(f, d)| (f, d.clone())).unwrap_or((0, (0.0, String::new())));
        if depth < TOLERANCE {
            continue;
        }
        let mut ranges = Vec::new();
        let mut start = None;
        for (f, (d, _)) in depths[i].iter().enumerate() {
            match (start, *d >= TOLERANCE) {
                (None, true) => start = Some(f),
                (Some(s), false) => {
                    ranges.push((s, f - 1));
                    start = None;
                }
                _ => {}
            }
        }
        if let Some(s) = start {
            ranges.push((s, clip.frames - 1));
        }
        out.push(Collision { parts: (body.parts[a].name.clone(), body.parts[b].name.clone()), depth, frame, into, ranges });
    }
    out.sort_by(|x, y| y.depth.total_cmp(&x.depth));
    (out, clip.frames, clip.fps)
}

/// See the module documentation.
#[test]
#[ignore = "reads the user's installed clips and avatar"]
fn collision_report() {
    let name = std::env::var("RIGGY_CLIP").unwrap_or("idle_neutral".into());
    let avatar = std::env::var("RIGGY_VRM").unwrap_or("~/.local/share/riggy/models/cyborg_girl.glb".into());
    let (found, frames, fps) = collisions(&name, &avatar);
    println!("legs from the clip: {}", clip_legs());
    println!("{name} on {avatar}: {frames} frames at {fps} fps, {} colliding pairs (deeper than {} cm)", found.len(), TOLERANCE * 100.0);
    for c in &found {
        let seconds: Vec<String> = c.ranges.iter().map(|&(s, e)| format!("{:.2}–{:.2} s", s as f32 / fps, e as f32 / fps)).collect();
        println!("  {:.1} cm  {} at {:.2} s; during {}", c.depth * 100.0, c.into, c.frame as f32 / fps, seconds.join(", "));
    }
}

#[test]
#[ignore = "reads the user's avatar"]
fn print_parts() {
    let avatar = std::env::var("RIGGY_VRM").unwrap_or("~/.local/share/riggy/models/cyborg_girl.glb".into());
    let rig = load_rig(&avatar);
    let path = avatar.replacen('~', &std::env::var("HOME").unwrap(), 1);
    let body = Body::new(&std::fs::read(&path).unwrap(), &rig).unwrap();
    for p in &body.parts {
        println!("{}", p.summary());
    }
}

/// Prints, for every installed clip, its deepest collisions on the avatar beyond the reference clip `idle_neutral`'s on the same pair of parts.
#[test]
#[ignore = "reads the user's installed clips and avatar"]
fn collision_survey() {
    let avatar = std::env::var("RIGGY_VRM").unwrap_or("~/.local/share/riggy/models/cyborg_girl.glb".into());
    let (reference, _, _) = collisions(REFERENCE, &avatar);
    let allowed = |c: &Collision| reference.iter().find(|r| r.parts == c.parts).map_or(0.0, |r| r.depth);
    for file in riggy::clips::installed() {
        let key = file.key();
        let (found, _, fps) = collisions(&key, &avatar);
        let worse: Vec<String> = found.iter().filter(|c| c.depth > allowed(c) + TOLERANCE).take(3).map(|c| format!("{:.1} cm {} at {:.2} s", (c.depth - allowed(c)) * 100.0, c.into, c.frame as f32 / fps)).collect();
        println!("{key}: {}", if worse.is_empty() { "clean".into() } else { worse.join("; ") });
    }
}

/// Whether a pair of parts involves the arm of `side` (0 left, 1 right) and a part that is not of that arm.
fn arm_against_body(c: &Collision, side: usize) -> bool {
    let prefix = ["left", "right"][side];
    let arm = |p: &str| p.starts_with(prefix) && ["UpperArm", "LowerArm", "Hand"].iter().any(|s| p.ends_with(s));
    arm(&c.parts.0) != arm(&c.parts.1)
}

/// For each arm, the smallest swing out at the shoulder, in whole degrees up to 30, that keeps the arm's collisions with the rest of the body within the reference clip's: the `actor.arm_hang` that makes the pack's calibration for the avatar clear the clip `name`.
#[test]
#[ignore = "reads the user's installed clips and avatar"]
fn clearing_arm_hang() {
    let name = std::env::var("RIGGY_CLIP").unwrap_or("idle_neutral".into());
    let avatar = std::env::var("RIGGY_VRM").unwrap_or("~/.local/share/riggy/models/cyborg_girl.glb".into());
    let (reference, _, _) = collisions(REFERENCE, &avatar);
    let allowed = |c: &Collision| reference.iter().find(|r| r.parts == c.parts).map_or(0.0, |r| r.depth);
    let base = pack_calibration(&name, &avatar).unwrap_or(Calibration { neutral: None, approved: Vec::new(), actor: Default::default(), avatar: Default::default() });
    let current = base.actor.arm_hang.unwrap_or([base.avatar.arm_hang; 2]);
    let mut found = current;
    for side in 0..2 {
        for swing in 0..=30 {
            let mut c = base.clone();
            let mut hang = current;
            hang[side] = current[side] - swing as f32;
            c.actor.arm_hang = Some(hang);
            let (hits, _, fps) = collisions_with(&name, &avatar, Some(&c));
            let worst = hits.iter().filter(|h| arm_against_body(h, side) && h.depth > allowed(h) + TOLERANCE).max_by(|a, b| a.depth.total_cmp(&b.depth));
            match worst {
                None => {
                    found[side] = hang[side];
                    println!("{} arm: clear with {swing} degrees more swing (actor.arm_hang {:.1})", ["left", "right"][side], hang[side]);
                    break;
                }
                Some(w) if swing % 5 == 0 && std::env::var("RIGGY_VERBOSE").is_ok() => println!("  {swing} degrees: {:.1} cm {} at {:.2} s", w.depth * 100.0, w.into, w.frame as f32 / fps),
                Some(w) if swing == 30 => println!("{} arm: still {:.1} cm {} at {:.2} s with 30 degrees", ["left", "right"][side], w.depth * 100.0, w.into, w.frame as f32 / fps),
                Some(_) => {}
            }
        }
    }
    println!("actor.arm_hang = [{:.1}, {:.1}] (was {:?})", found[0], found[1], base.actor.arm_hang);
}
