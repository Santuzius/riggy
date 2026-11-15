//! Test support: an installed avatar's humanoid rest pose read straight from its model file, for tests over the user's installed clips and avatars.

use std::collections::HashMap;

use bevy::math::Affine3A;
use bevy::prelude::*;

use crate::avatar::{Humanoid, HumanoidBone as B, PoseBone};

/// The rest positions of the VRM 1.0 avatar `name` in `~/.local/share/riggy/models/`, in metres, the figure facing +Z.
pub fn vrm(name: &str) -> Humanoid {
    let path = riggy::files::data_dir().join("models").join(format!("{name}.vrm"));
    let bytes = std::fs::read(&path).unwrap();
    let n = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
    let gltf: serde_json::Value = serde_json::from_slice(&bytes[20..20 + n]).unwrap();
    let nodes = gltf["nodes"].as_array().unwrap();
    let mut parent = HashMap::new();
    for (i, node) in nodes.iter().enumerate() {
        for c in node["children"].as_array().into_iter().flatten() {
            parent.insert(c.as_u64().unwrap() as usize, i);
        }
    }
    let floats = |v: &serde_json::Value, d: &[f32]| v.as_array().map_or(d.to_vec(), |a| a.iter().map(|x| x.as_f64().unwrap() as f32).collect());
    let world = |mut i: usize| {
        let mut m = Affine3A::IDENTITY;
        loop {
            let t = floats(&nodes[i]["translation"], &[0.0; 3]);
            let r = floats(&nodes[i]["rotation"], &[0.0, 0.0, 0.0, 1.0]);
            m = Affine3A::from_rotation_translation(Quat::from_xyzw(r[0], r[1], r[2], r[3]), Vec3::new(t[0], t[1], t[2])) * m;
            match parent.get(&i) {
                Some(&p) => i = p,
                None => return m,
            }
        }
    };
    let mut h = Humanoid::default();
    for (name, bone) in gltf["extensions"]["VRMC_vrm"]["humanoid"]["humanBones"].as_object().unwrap() {
        if let Ok(b) = name.parse::<B>() {
            let p: Vec3 = world(bone["node"].as_u64().unwrap() as usize).translation.into();
            h.bones.insert(b, PoseBone::new(Entity::PLACEHOLDER, Transform::from_translation(p), Affine3A::IDENTITY));
        }
    }
    h
}
