//! A window with a title, some text and buttons.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::Picture;
use super::strokes::{BRIGHT, FINE, NORMAL, TEXT, at, between, frame, stroke, words};

pub fn picture(rng: &mut Rng) -> Picture {
    let half = at(between(rng, 0.75, 0.95), between(rng, 0.5, 0.68));
    let (left, top) = (-half.x, half.y);
    let mut picture = frame(Vector2::ZERO, half, NORMAL, (0.0, 0.3));
    let bar = top - 0.18;
    picture.push(stroke(
        at(left, bar),
        at(half.x, bar),
        FINE,
        NORMAL,
        (0.2, 0.35),
    ));
    let title = between(rng, 0.3, 0.8);
    picture.extend(words(
        rng,
        at(left + 0.1, top - 0.09),
        title,
        BRIGHT,
        (0.3, 0.4),
    ));
    let cross = at(half.x - 0.1, top - 0.09);
    for way in [at(0.035, 0.035), at(0.035, -0.035)] {
        picture.push(stroke(cross - way, cross + way, FINE, NORMAL, (0.35, 0.4)));
    }
    let lines = rng.u8(2..=4);
    let bottom = -half.y + 0.3;
    let step = (bar - bottom) / f32::from(lines);
    for line in 0..lines {
        let y = bar - step * (f32::from(line) + 0.5);
        let start = 0.4 + 0.4 * f32::from(line) / f32::from(lines);
        let length = 2.0 * half.x - 0.2 - between(rng, 0.0, 0.5);
        picture.extend(words(
            rng,
            at(left + 0.1, y),
            length,
            NORMAL,
            (start, start + 0.1),
        ));
    }
    let buttons = rng.u8(1..=3);
    for button in 0..buttons {
        let middle = at(half.x - 0.25 - 0.44 * f32::from(button), -half.y + 0.16);
        let light = if button == 0 { BRIGHT } else { NORMAL };
        picture.extend(frame(middle, at(0.18, 0.08), light, (0.8, 0.95)));
        picture.push(stroke(
            middle - at(0.09, 0.0),
            middle + at(0.09, 0.0),
            TEXT,
            light,
            (0.9, 1.0),
        ));
    }
    picture
}
