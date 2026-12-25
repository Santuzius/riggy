//! The steps of a program from top to bottom, one of them with a second way out.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::Picture;
use super::strokes::{BRIGHT, FINE, NORMAL, at, frame, path, stroke, words};

pub fn picture(rng: &mut Rng) -> Picture {
    const HALF: Vector2 = Vector2::new(0.32, 0.11);
    let steps = rng.u8(3..=4);
    let choice = rng.u8(1..steps);
    let side = if rng.bool() { 1.0 } else { -1.0 };
    let x = -0.35 * side;
    let step = 1.4 / f32::from(steps);
    let y = |number: u8| 0.7 - step * (f32::from(number) + 0.5);
    let time = |number: f32| (number / f32::from(steps)).clamp(0.0, 1.0);
    let arrow = |points: &[Vector2], drawn: (f32, f32)| {
        let mut picture = path(points, FINE, NORMAL, drawn);
        let end = points[points.len() - 1];
        let back = (points[points.len() - 2] - end).normalized() * 0.07;
        for wing in [back.rotated(0.6), back.rotated(-0.6)] {
            let shown = (drawn.1 - 0.01, drawn.1);
            picture.push(stroke(end, end + wing, FINE, NORMAL, shown));
        }
        for line in &mut picture {
            line.flows = true;
        }
        picture
    };
    let mut picture = Picture::new();
    let mut labelled = |rng: &mut Rng, middle: Vector2, light: f32, drawn: (f32, f32)| {
        let mut shape = frame(middle, HALF, light, drawn);
        shape.extend(words(
            rng,
            middle - at(HALF.x * 0.7, 0.0),
            HALF.x * 1.4,
            light,
            drawn,
        ));
        picture.append(&mut shape);
    };
    for number in 0..steps {
        let middle = at(x, y(number));
        let drawn = (time(f32::from(number)), time(f32::from(number) + 0.6));
        if number != choice {
            labelled(rng, middle, NORMAL, drawn);
        }
    }
    let branch = at(-x + 0.12 * side, y(choice));
    let decided = f32::from(choice);
    labelled(
        rng,
        branch,
        NORMAL,
        (time(decided + 0.8), time(decided + 1.0)),
    );
    let middle = at(x, y(choice));
    let tips = [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0), (0.0, 1.0)];
    let diamond = at(0.24, 0.16);
    picture.extend(path(
        &tips.map(|(x, y)| middle + at(x, y) * diamond),
        FINE,
        BRIGHT,
        (time(decided), time(decided + 0.6)),
    ));
    picture.extend(arrow(
        &[
            middle + at(diamond.x * side, 0.0),
            branch - at(HALF.x * side, 0.0),
        ],
        (time(decided + 0.6), time(decided + 0.8)),
    ));
    for number in 1..steps {
        let height = |number| if number == choice { diamond.y } else { HALF.y };
        let (above, below) = (number - 1, number);
        picture.extend(arrow(
            &[
                at(x, y(above) - height(above)),
                at(x, y(below) + height(below)),
            ],
            (time(f32::from(above) + 0.6), time(f32::from(above) + 1.0)),
        ));
    }
    picture
}
