//! Lines of code that are being written.

use fastrand::Rng;

use super::Picture;
use super::strokes::{BRIGHT, DIM, NORMAL, TEXT, at, between, dot, words};

pub fn picture(rng: &mut Rng) -> Picture {
    let lines = rng.u8(7..=10);
    let step = 1.3 / f32::from(lines);
    let mut depth = 0_u8;
    let mut picture = Picture::new();
    for line in 0..lines {
        let drawn = (
            f32::from(line) / f32::from(lines),
            f32::from(line + 1) / f32::from(lines),
        );
        let y = 0.65 - step * (f32::from(line) + 0.5);
        picture.push(dot(at(-0.95, y), TEXT, DIM, (drawn.0, drawn.0 + 0.01)));
        // Now and then an empty line.
        if line > 0 && rng.f32() < 0.1 {
            continue;
        }
        let x = -0.78 + 0.16 * f32::from(depth);
        let length = between(rng, 0.3, 0.92 - x);
        let mut text = words(rng, at(x, y), length, NORMAL, drawn);
        // A keyword.
        if rng.f32() < 0.5 {
            text[0].light = BRIGHT;
        }
        picture.append(&mut text);
        depth = match rng.u8(..10) {
            0..=3 => (depth + 1).min(3),
            4..=6 => depth.saturating_sub(1),
            _ => depth,
        };
    }
    picture
}
