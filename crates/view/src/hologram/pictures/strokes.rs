//! What the pictures are drawn with: lines, boxes and words, in a few widths and strengths.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::{Picture, Stroke};

pub const FINE: f32 = 0.028;
pub const TEXT: f32 = 0.042;
pub const BOLD: f32 = 0.11;
pub const DOT: f32 = 0.13;

pub const BRIGHT: f32 = 1.0;
pub const NORMAL: f32 = 0.7;
pub const DIM: f32 = 0.35;

pub fn at(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

pub fn between(rng: &mut Rng, from: f32, to: f32) -> f32 {
    from + (to - from) * rng.f32()
}

pub fn stroke(from: Vector2, to: Vector2, width: f32, light: f32, drawn: (f32, f32)) -> Stroke {
    Stroke {
        from,
        to,
        width,
        light,
        drawn,
        flows: false,
        joined: (None, None),
    }
}

pub fn dot(place: Vector2, width: f32, light: f32, drawn: (f32, f32)) -> Stroke {
    stroke(place, place, width, light, drawn)
}

/// A line through all the points, drawn from the first to the last.
pub fn path(points: &[Vector2], width: f32, light: f32, drawn: (f32, f32)) -> Picture {
    let lengths = points.windows(2).map(|ends| ends[0].distance_to(ends[1]));
    let whole: f32 = lengths.sum::<f32>().max(f32::EPSILON);
    let time = |length: f32| drawn.0 + (drawn.1 - drawn.0) * length / whole;
    let mut done = 0.0;
    // Sharp corners keep their round ends.
    let bend = |corner: usize| {
        let at = points.get(corner.checked_sub(1)?..=corner + 1)?;
        let angle = (at[1] - at[0]).angle_to(at[2] - at[1]);
        (angle.abs() < 0.8).then_some(angle)
    };
    points
        .windows(2)
        .enumerate()
        .map(|(number, ends)| {
            let start = done;
            done += ends[0].distance_to(ends[1]);
            let drawn = (time(start), time(done).min(1.0));
            Stroke {
                joined: (bend(number), bend(number + 1)),
                ..stroke(ends[0], ends[1], width, light, drawn)
            }
        })
        .collect()
}

/// The outline of a box around `middle`.
pub fn frame(middle: Vector2, half: Vector2, light: f32, drawn: (f32, f32)) -> Picture {
    let corners = [
        (-1.0, 1.0),
        (1.0, 1.0),
        (1.0, -1.0),
        (-1.0, -1.0),
        (-1.0, 1.0),
    ];
    path(
        &corners.map(|(x, y)| middle + at(x, y) * half),
        FINE,
        light,
        drawn,
    )
}

/// Words that nobody can read, on a line from `start` that is at most `length` long.
pub fn words(rng: &mut Rng, start: Vector2, length: f32, light: f32, drawn: (f32, f32)) -> Picture {
    const GAP: f32 = 0.1;
    let mut ends = Vec::new();
    let mut x = 0.0;
    loop {
        let word = between(rng, 0.03, 0.3);
        if x + word > length {
            break;
        }
        ends.push((x, x + word));
        x += word + GAP;
    }
    if ends.is_empty() {
        ends.push((0.0, length));
    }
    let whole = ends.last().map_or(1.0, |word| word.1);
    let time = |x: f32| drawn.0 + (drawn.1 - drawn.0) * x / whole;
    ends.into_iter()
        .map(|(from, to)| {
            let light = light * between(rng, 0.65, 1.0);
            stroke(
                start + at(from, 0.0),
                start + at(to, 0.0),
                TEXT,
                light,
                (time(from), time(to)),
            )
        })
        .collect()
}
