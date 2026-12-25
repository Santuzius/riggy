//! The pictures Riggy projects. They consist of glowing strokes, and most of them are different every time: code, diagrams and windows whose text nobody can read. Without Godot's nodes, so that tests can look at them.

use std::f32::consts::{PI, TAU};

use fastrand::Rng;
use godot::prelude::Vector2;

/// How far a picture reaches from its middle to the sides, up and down.
#[cfg(test)]
pub const REACH: Vector2 = Vector2::new(1.0, 0.75);

/// A straight line with round ends; without a length it is a dot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stroke {
    pub from: Vector2,
    pub to: Vector2,
    pub width: f32,
    /// From 0 to 1.
    pub light: f32,
    /// When it begins and ends to appear while the picture is drawn, from 0 to 1.
    pub drawn: (f32, f32),
    /// Pulses of light run along it.
    pub flows: bool,
    /// Another stroke continues it at its beginning or its end, turned by this angle. It has no round end there, since the light of both would add up.
    pub joined: (Option<f32>, Option<f32>),
}

pub type Picture = Vec<Stroke>;

/// What Riggy projects while an agent works.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    Code,
    Tree,
    Network,
    Flow,
    Dialog,
    Chart,
}

impl Work {
    const DIAGRAMS: [Self; 5] = [
        Self::Tree,
        Self::Network,
        Self::Flow,
        Self::Dialog,
        Self::Chart,
    ];

    /// What comes after this: code about half of the time, and no diagram twice in a row.
    pub fn next(self, rng: &mut Rng) -> Self {
        if rng.f32() < 0.45 {
            return Self::Code;
        }
        let others: Vec<Self> = Self::DIAGRAMS
            .into_iter()
            .filter(|&work| work != self)
            .collect();
        others[rng.usize(..others.len())]
    }

    pub fn picture(self, rng: &mut Rng) -> Picture {
        match self {
            Self::Code => code(rng),
            Self::Tree => tree(rng),
            Self::Network => network(rng),
            Self::Flow => flow(rng),
            Self::Dialog => dialog(rng),
            Self::Chart => chart(rng),
        }
    }
}

const FINE: f32 = 0.028;
const TEXT: f32 = 0.042;
const BOLD: f32 = 0.11;
const DOT: f32 = 0.13;

const BRIGHT: f32 = 1.0;
const NORMAL: f32 = 0.7;
const DIM: f32 = 0.35;

fn at(x: f32, y: f32) -> Vector2 {
    Vector2::new(x, y)
}

fn between(rng: &mut Rng, from: f32, to: f32) -> f32 {
    from + (to - from) * rng.f32()
}

fn stroke(from: Vector2, to: Vector2, width: f32, light: f32, drawn: (f32, f32)) -> Stroke {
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

fn dot(place: Vector2, width: f32, light: f32, drawn: (f32, f32)) -> Stroke {
    stroke(place, place, width, light, drawn)
}

/// A line through all the points, drawn from the first to the last.
fn path(points: &[Vector2], width: f32, light: f32, drawn: (f32, f32)) -> Picture {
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
fn frame(middle: Vector2, half: Vector2, light: f32, drawn: (f32, f32)) -> Picture {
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
fn words(rng: &mut Rng, start: Vector2, length: f32, light: f32, drawn: (f32, f32)) -> Picture {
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

/// Lines of code that are being written.
fn code(rng: &mut Rng) -> Picture {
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

/// A tree that grows from the top or from the left.
fn tree(rng: &mut Rng) -> Picture {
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

/// A neural network whose connections light up.
fn network(rng: &mut Rng) -> Picture {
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

/// The steps of a program from top to bottom, one of them with a second way out.
fn flow(rng: &mut Rng) -> Picture {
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

/// A window with a title, some text and buttons.
fn dialog(rng: &mut Rng) -> Picture {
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

/// Axes with bars or a curve.
fn chart(rng: &mut Rng) -> Picture {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn check(picture: &Picture, name: &str) {
        assert!(
            (3..220).contains(&picture.len()) || name == "tick",
            "{name}"
        );
        for stroke in picture {
            for end in [stroke.from, stroke.to] {
                let inside = end.x.abs() <= REACH.x && end.y.abs() <= REACH.y;
                assert!(inside, "{name} reaches {end}");
            }
            let (start, end) = stroke.drawn;
            let in_time = 0.0 <= start && start <= end && end <= 1.001;
            assert!(in_time, "{name} is drawn from {start} to {end}");
            assert!((0.0..=1.0).contains(&stroke.light), "{name}");
        }
    }

    #[test]
    fn every_picture_stays_in_its_space_and_time() {
        let mut rng = Rng::with_seed(7);
        for _ in 0..300 {
            for work in Work::DIAGRAMS.into_iter().chain([Work::Code]) {
                check(&work.picture(&mut rng), &format!("{work:?}"));
            }
            check(&plan(&mut rng), "plan");
        }
        check(&question(), "question");
        check(&tick(), "tick");
        check(&ring(), "ring");
    }

    #[test]
    fn the_ring_has_no_seam() {
        let ring = ring();
        let bends = ring
            .iter()
            .flat_map(|stroke| [stroke.joined.0, stroke.joined.1]);
        let bends: Vec<f32> = bends.flatten().collect();
        assert_eq!(bends.len(), 2 * ring.len());
        assert!(bends.iter().all(|bend| (bend - bends[0]).abs() < 1e-3));
    }

    #[test]
    fn the_work_varies() {
        let mut rng = Rng::with_seed(7);
        let mut work = Work::Code;
        let mut code = 0;
        for _ in 0..1000 {
            let next = work.next(&mut rng);
            assert!(next == Work::Code || next != work);
            code += i32::from(next == Work::Code);
            work = next;
        }
        assert!((350..550).contains(&code));
    }
}
