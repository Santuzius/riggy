//! The signs that always look the same, and the plan.

use std::f32::consts::{PI, TAU};

use fastrand::Rng;
use godot::prelude::Vector2;

use super::Picture;
use super::strokes::{BOLD, BRIGHT, NORMAL, TEXT, at, between, dot, frame, path, stroke, words};

/// The ring that Riggy shows when there is nothing to tell.
pub fn ring() -> Picture {
    const STROKES: u8 = 40;
    let points: Vec<Vector2> = (0..=STROKES)
        .map(|step| {
            let angle = f32::from(step) / f32::from(STROKES) * TAU;
            at(angle.sin(), angle.cos()) * 0.36
        })
        .collect();
    let mut picture = path(&points, BOLD, BRIGHT, (0.0, 1.0));
    // The end goes on where it began.
    let bend = -TAU / f32::from(STROKES);
    picture[0].joined.0 = Some(bend);
    if let Some(last) = picture.last_mut() {
        last.joined.1 = Some(bend);
    }
    picture
}

/// A question mark.
pub fn question() -> Picture {
    let middle = at(0.0, 0.32);
    let bow = (0..=30_u8).map(|step| {
        let angle = PI * 0.95 - f32::from(step) / 30.0 * TAU * 0.62;
        middle + at(angle.cos(), angle.sin()) * 0.33
    });
    let points: Vec<Vector2> = bow.chain([at(0.0, -0.12), at(0.0, -0.28)]).collect();
    let mut picture = path(&points, BOLD, BRIGHT, (0.0, 0.8));
    picture.push(dot(at(0.0, -0.6), BOLD * 1.4, BRIGHT, (0.85, 1.0)));
    picture
}

/// A tick.
pub fn tick() -> Picture {
    let points = [at(-0.5, 0.0), at(-0.14, -0.4), at(0.55, 0.45)];
    path(&points, BOLD * 1.15, BRIGHT, (0.0, 1.0))
}

/// A sheet with a list of steps.
pub fn plan(rng: &mut Rng) -> Picture {
    const STEPS: u8 = 4;
    let mut picture = frame(Vector2::ZERO, at(0.56, 0.72), NORMAL, (0.0, 0.3));
    picture.push(stroke(
        at(-0.2, 0.55),
        at(0.2, 0.55),
        TEXT * 1.3,
        BRIGHT,
        (0.25, 0.35),
    ));
    for step in 0..STEPS {
        let y = 0.28 - 0.26 * f32::from(step);
        let start = 0.35 + 0.65 * f32::from(step) / f32::from(STEPS);
        let half = start + 0.08;
        picture.extend(frame(at(-0.38, y), at(0.065, 0.065), BRIGHT, (start, half)));
        let length = between(rng, 0.35, 0.62);
        picture.extend(words(
            rng,
            at(-0.2, y),
            length,
            NORMAL,
            (half, start + 0.16),
        ));
    }
    picture
}
