//! Axes with bars or a curve.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::Picture;
use super::strokes::{BOLD, BRIGHT, DOT, FINE, NORMAL, TEXT, at, between, dot, path, stroke};

pub fn picture(rng: &mut Rng) -> Picture {
    let (left, bottom) = (-0.88, -0.62);
    let mut picture = path(
        &[at(left, 0.65), at(left, bottom), at(0.92, bottom)],
        FINE,
        NORMAL,
        (0.0, 0.25),
    );
    let count = rng.u8(5..=9);
    let step = 1.7 / f32::from(count);
    let mut height = between(rng, 0.2, 0.9);
    let tops: Vec<Vector2> = (0..count)
        .map(|number| {
            height = (height + between(rng, -0.45, 0.45)).clamp(0.12, 1.1);
            at(left + step * (f32::from(number) + 0.6), bottom + height)
        })
        .collect();
    if rng.bool() {
        picture.extend(path(&tops, TEXT, BRIGHT, (0.25, 0.95)));
        picture.extend(tops.iter().map(|&top| {
            let time = 0.25 + 0.7 * (top.x - left) / 1.8;
            dot(top, DOT * 0.8, NORMAL, (time, (time + 0.05).min(1.0)))
        }));
    } else {
        for (number, &top) in tops.iter().enumerate() {
            let start = 0.25 + 0.6 * number as f32 / f32::from(count);
            let foot = at(top.x, bottom + 0.09);
            let light = between(rng, 0.45, 1.0);
            picture.push(stroke(foot, top, BOLD, light, (start, start + 0.15)));
        }
    }
    picture
}
