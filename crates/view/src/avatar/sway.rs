//! The movements an avatar repeats while it stays where it is, as strong as the user wants them.

use godot::classes::animation::{LoopMode, TrackType};
use godot::classes::{Animation, AnimationPlayer};
use godot::prelude::*;

/// Every position and rotation in the animations that repeat, as designed. What plays once, such as a nod, and single numbers, such as those of the eyelids, stay as they are.
#[derive(Default)]
pub struct Sway {
    keys: Vec<Key>,
    /// 1 is as designed.
    strength: Option<f32>,
}

struct Key {
    animation: Gd<Animation>,
    track: i32,
    number: i32,
    designed: Vector3,
}

impl Sway {
    /// Gives the players animations of their own, because Godot shares them between all copies of a scene.
    pub fn of(players: &mut [Gd<AnimationPlayer>]) -> Self {
        let keys = players.iter_mut().flat_map(own_animations).flat_map(keys);
        Self {
            keys: keys.collect(),
            strength: None,
        }
    }

    pub fn set_strength(&mut self, strength: f32) {
        if self.strength.replace(strength) == Some(strength) {
            return;
        }
        for key in &mut self.keys {
            let value = (key.designed * strength).to_variant();
            key.animation
                .track_set_key_value(key.track, key.number, &value);
        }
    }
}

fn own_animations(player: &mut Gd<AnimationPlayer>) -> Vec<Gd<Animation>> {
    let playing = player.get_current_animation();
    let mut own = Vec::new();
    for name in player.get_animation_library_list().iter_shared() {
        let Some(shared) = player.get_animation_library(&name) else {
            continue;
        };
        let mut library = shared.duplicate_resource();
        for name in shared.get_animation_list().iter_shared() {
            let Some(animation) = shared.get_animation(&name) else {
                continue;
            };
            let animation = animation.duplicate_resource();
            library.remove_animation(&name);
            library.add_animation(&name, &animation);
            own.push(animation);
        }
        player.remove_animation_library(&name);
        player.add_animation_library(&name, &library);
    }
    if !playing.is_empty() {
        player.play_ex().name(&playing).done();
    }
    own
}

fn keys(animation: Gd<Animation>) -> Vec<Key> {
    if animation.get_loop_mode() == LoopMode::NONE {
        return Vec::new();
    }
    let tracks = (0..animation.get_track_count())
        .filter(|&track| animation.track_get_type(track) == TrackType::VALUE);
    tracks
        .flat_map(|track| {
            (0..animation.track_get_key_count(track)).map(move |number| (track, number))
        })
        .filter_map(|(track, number)| {
            let designed = animation.track_get_key_value(track, number);
            Some(Key {
                animation: animation.clone(),
                track,
                number,
                designed: designed.try_to().ok()?,
            })
        })
        .collect()
}
