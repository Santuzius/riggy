//! A tree that grows from the top or from the left.

use fastrand::Rng;

use super::Picture;
use super::strokes::{BRIGHT, DIM, DOT, FINE, NORMAL, at, dot, path};

pub fn picture(rng: &mut Rng) -> Picture {
    /// A node with its place among its siblings, from 0 to 1, and the number of its parent on the level above.
    struct Node {
        place: f32,
        parent: usize,
    }
    let mut levels = vec![vec![Node {
        place: 0.5,
        parent: 0,
    }]];
    let depth = rng.usize(3..=4);
    while levels.len() < depth {
        let above = levels.last().map_or(0, Vec::len);
        let mut parents = Vec::new();
        for parent in 0..above {
            let least = usize::from(parents.is_empty() && parent + 1 == above) * 2;
            let children = rng
                .usize(least.min(3)..=3)
                .max(usize::from(levels.len() == 1) * 2);
            parents.extend(std::iter::repeat_n(parent, children));
        }
        parents.truncate(7);
        let count = parents.len() as f32;
        let places = parents.into_iter().enumerate();
        levels.push(
            places
                .map(|(number, parent)| Node {
                    place: (number as f32 + 0.5) / count,
                    parent,
                })
                .collect(),
        );
    }
    let sideways = rng.bool();
    let spot = |level: usize, place: f32| {
        let down = 2.0 * level as f32 / (depth - 1) as f32 - 1.0;
        let across = 2.0 * place - 1.0;
        if sideways {
            at(0.85 * down, 0.65 * across)
        } else {
            at(0.9 * across, -0.6 * down)
        }
    };
    let time = |level: f32| (level / depth as f32).clamp(0.0, 1.0);
    let mut picture = Picture::new();
    for (level, nodes) in levels.iter().enumerate() {
        let now = level as f32;
        for node in nodes {
            let place = spot(level, node.place);
            if level > 0 {
                let parent = spot(level - 1, levels[level - 1][node.parent].place);
                // Right angles, with the bend half way.
                let half = (parent + place) / 2.0;
                let bends = if sideways {
                    [at(half.x, parent.y), at(half.x, place.y)]
                } else {
                    [at(parent.x, half.y), at(place.x, half.y)]
                };
                let way = [parent, bends[0], bends[1], place];
                picture.extend(path(&way, FINE, DIM, (time(now - 0.4), time(now + 0.3))));
            }
            let light = if rng.f32() < 0.3 { BRIGHT } else { NORMAL };
            picture.push(dot(place, DOT, light, (time(now + 0.3), time(now + 0.6))));
        }
    }
    picture
}
