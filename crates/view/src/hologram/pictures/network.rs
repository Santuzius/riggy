//! A neural network whose connections light up.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::Picture;
use super::strokes::{DOT, FINE, at, between, dot, stroke};

pub fn picture(rng: &mut Rng) -> Picture {
    let layers: Vec<Vec<Vector2>> = {
        let count = rng.usize(3..=5);
        (0..count)
            .map(|layer| {
                let x = 0.85 * (2.0 * layer as f32 / (count - 1) as f32 - 1.0);
                let neurons = rng.usize(2..=5);
                let step = 1.3 / neurons as f32;
                (0..neurons)
                    .map(|neuron| {
                        let y = 0.65 - step * (neuron as f32 + 0.5);
                        at(
                            x + between(rng, -0.06, 0.06),
                            y + between(rng, -0.12, 0.12) * step,
                        )
                    })
                    .collect()
            })
            .collect()
    };
    let time = |layer: f32| (layer / layers.len() as f32).clamp(0.0, 1.0);
    let mut picture = Picture::new();
    for (number, pair) in layers.windows(2).enumerate() {
        let drawn = (time(number as f32 + 0.5), time(number as f32 + 1.1));
        for &from in &pair[0] {
            for &to in &pair[1] {
                let mut connection = stroke(from, to, FINE * 0.7, between(rng, 0.1, 0.5), drawn);
                connection.flows = rng.f32() < 0.4;
                picture.push(connection);
            }
        }
    }
    for (number, layer) in layers.iter().enumerate() {
        let drawn = (time(number as f32), time(number as f32 + 0.5));
        for &neuron in layer {
            picture.push(dot(neuron, DOT, between(rng, 0.5, 1.0), drawn));
        }
    }
    picture
}
