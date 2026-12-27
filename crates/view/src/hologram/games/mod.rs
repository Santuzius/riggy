//! The games Riggy plays with itself while an agent waits for a task. They leave the corner with the small sign free. Without Godot's nodes, so that tests can play them.

mod ball;
mod blocks;
mod snake;

use fastrand::Rng;
use godot::prelude::Vector2;

use super::pictures::Picture;
use super::pictures::strokes::{DIM, at, frame};

/// The space of the games that are wider than high: below the small sign.
const MIDDLE: Vector2 = Vector2::new(0.0, -0.14);
const HALF: Vector2 = Vector2::new(0.79, 0.36);

/// The longest time a game goes on at once, in seconds, however long the last picture took.
const LONGEST: f32 = 0.1;

pub trait Game {
    /// Goes on. Returns whether it looks different now.
    fn go_on(&mut self, delta: f32, rng: &mut Rng) -> bool;
    fn picture(&self) -> Picture;
    /// Where it happens: Riggy looks there.
    fn focus(&self) -> Vector2;
    /// How many rounds are over. The next one begins by itself.
    fn rounds(&self) -> u32;
}

/// The games that take turns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ball,
    Snake,
    Blocks,
}

impl Kind {
    pub const ALL: [Self; 3] = [Self::Ball, Self::Snake, Self::Blocks];

    /// Another one than `last`.
    pub fn after(last: Option<Self>, rng: &mut Rng) -> Self {
        let others: Vec<Self> = Self::ALL
            .into_iter()
            .filter(|&kind| Some(kind) != last)
            .collect();
        others[rng.usize(..others.len())]
    }

    pub fn start(self, rng: &mut Rng) -> Box<dyn Game> {
        match self {
            Self::Ball => Box::new(ball::Ball::new(rng)),
            Self::Snake => Box::new(snake::Snake::new(rng)),
            Self::Blocks => Box::new(blocks::Blocks::new(rng)),
        }
    }
}

/// Lets time pass in steps of the same length. Returns how many of them are over.
fn steps(left: &mut f32, delta: f32, step: f32) -> u32 {
    *left -= delta.min(LONGEST);
    let mut over = 0;
    while *left <= 0.0 {
        *left += step;
        over += 1;
    }
    over
}

/// The edge of the space of the wide games.
fn edge() -> Picture {
    frame(MIDDLE, HALF, DIM, (0.0, 0.6))
}

/// The middle of a cell on a grid around `middle`, counted from its lower left corner.
fn cell(middle: Vector2, size: f32, grid: (i32, i32), place: (i32, i32)) -> Vector2 {
    let from_middle = |place: i32, count: i32| (place as f32 - (count - 1) as f32 / 2.0) * size;
    middle + at(from_middle(place.0, grid.0), from_middle(place.1, grid.1))
}

#[cfg(test)]
mod tests {
    use super::super::pictures::signs::{clock, question, sheet, small, tick};
    use super::super::pictures::tests::check;
    use super::*;

    #[test]
    fn games_stay_in_the_dome_and_leave_the_corner_free() {
        // The lower left corner of all small signs.
        let signs = [clock(), question(), sheet(), tick()].map(small);
        let corner = signs.iter().flatten().fold(at(1.0, 1.0), |corner, sign| {
            let low = |end: Vector2| end - Vector2::ONE * sign.width / 2.0;
            let low = low(sign.from).coord_min(low(sign.to));
            corner.coord_min(low)
        });
        let mut rng = Rng::with_seed(5);
        for kind in Kind::ALL {
            let mut game = kind.start(&mut rng);
            let mut changes = 0;
            for _ in 0..30 * 300 {
                changes += i32::from(game.go_on(1.0 / 30.0, &mut rng));
                let picture = game.picture();
                check(&picture, &format!("{kind:?}"));
                assert!(game.focus().x.abs() <= 1.0 && game.focus().y.abs() <= 0.8);
                for stroke in picture {
                    let far = stroke.from.coord_max(stroke.to);
                    let far = far + Vector2::ONE * stroke.width / 2.0;
                    let is_free = far.x < corner.x - 0.03 || far.y < corner.y - 0.03;
                    assert!(is_free, "{kind:?} reaches {far}, the sign {corner}");
                }
            }
            assert!(changes > 1000, "{kind:?} changed {changes} times");
        }
    }

    #[test]
    fn no_game_comes_twice_in_a_row() {
        let mut rng = Rng::with_seed(5);
        let mut last = None;
        for _ in 0..100 {
            let next = Kind::after(last, &mut rng);
            assert_ne!(Some(next), last);
            last = Some(next);
        }
    }
}
