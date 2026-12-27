//! The signs that always look the same, and the plan.

use std::f32::consts::{PI, TAU};

use fastrand::Rng;
use godot::prelude::Vector2;
use riggy_domain::agent::AgentState;

use super::strokes::{BOLD, BRIGHT, NORMAL, TEXT, at, between, dot, frame, path, stroke, words};
use super::{Picture, Stroke};

/// Where the small signs are: at the top right, as the user sees it, and low enough for the upper lid not to cover them.
const CORNER: Vector2 = Vector2::new(0.665, 0.42);
/// How large they are, and how thick their strokes, compared with the large ones.
const SMALL: f32 = 0.19;
const SMALL_STROKES: f32 = 0.42;

/// The ring that Riggy shows when there is nothing to tell. It leaves the camera free.
pub fn ring() -> Picture {
    circle(0.62, BOLD * 0.7, (0.0, 1.0))
}

/// A clock.
pub fn clock() -> Picture {
    let mut picture = circle(0.6, BOLD, (0.0, 0.7));
    let hands = [at(0.0, 0.4), Vector2::ZERO, at(0.33, -0.15)];
    picture.extend(path(&hands, BOLD, BRIGHT, (0.75, 1.0)));
    picture
}

/// The sign that stands for a state, always the same.
pub fn of(state: AgentState) -> Option<Picture> {
    match state {
        AgentState::Waiting => Some(clock()),
        AgentState::Question => Some(question()),
        AgentState::Done => Some(tick()),
        AgentState::Plan => Some(sheet()),
        AgentState::Working => None,
    }
}

/// The small form of a sign, for the corner.
pub fn small(sign: Picture) -> Picture {
    let small = |stroke: Stroke| Stroke {
        from: CORNER + stroke.from * SMALL,
        to: CORNER + stroke.to * SMALL,
        width: stroke.width * SMALL_STROKES,
        ..stroke
    };
    sign.into_iter().map(small).collect()
}

fn circle(radius: f32, width: f32, drawn: (f32, f32)) -> Picture {
    const STROKES: u8 = 40;
    let points: Vec<Vector2> = (0..=STROKES)
        .map(|step| {
            let angle = f32::from(step) / f32::from(STROKES) * TAU;
            at(angle.sin(), angle.cos()) * radius
        })
        .collect();
    let mut picture = path(&points, width, BRIGHT, drawn);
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

/// A sheet with a few lines, plain enough to be recognised when it is small.
pub fn sheet() -> Picture {
    const WIDTH: f32 = 0.085;
    let corners = [
        (-1.0, 1.0),
        (1.0, 1.0),
        (1.0, -1.0),
        (-1.0, -1.0),
        (-1.0, 1.0),
    ];
    let corners = corners.map(|(x, y)| at(0.44 * x, 0.56 * y));
    let mut picture = path(&corners, WIDTH, BRIGHT, (0.0, 0.6));
    for (y, end, drawn) in [(0.2, 0.2, (0.6, 0.8)), (-0.16, 0.06, (0.8, 1.0))] {
        picture.push(stroke(at(-0.2, y), at(end, y), WIDTH, BRIGHT, drawn));
    }
    picture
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
