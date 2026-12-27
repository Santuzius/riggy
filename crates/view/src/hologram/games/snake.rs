//! A snake that eats dots and grows until it has no way out.

use std::collections::VecDeque;

use fastrand::Rng;
use godot::prelude::Vector2;

use super::super::pictures::Picture;
use super::super::pictures::strokes::{BRIGHT, DIM, NORMAL, dot, path};
use super::{Game, LONGEST, MIDDLE, cell, edge, steps};

type Place = (i32, i32);

const GRID: (i32, i32) = (15, 7);
const CELL: f32 = 0.1;
const WIDTH: f32 = 0.062;
/// Seconds for the way from one cell to the next.
const STEP: f32 = 0.12;
const LENGTH: i32 = 5;
/// How many cells it grows with every dot.
const GROWTH: u32 = 3;
/// Seconds until the next one comes.
const PAUSE: f32 = 1.0;

pub struct Snake {
    /// From its head to its end, and one cell more: the one its end is leaving.
    body: VecDeque<Place>,
    food: Place,
    /// How many cells it still grows, and whether it does so in this step.
    grows: u32,
    is_growing: bool,
    /// Seconds until the next step.
    left: f32,
    /// Seconds until the next snake comes, once this one is stuck.
    stuck: Option<f32>,
    rounds: u32,
}

impl Snake {
    pub fn new(rng: &mut Rng) -> Self {
        let row = rng.i32(1..GRID.1 - 1);
        let mut game = Self {
            body: (0..=LENGTH).map(|back| (LENGTH + 1 - back, row)).collect(),
            food: (0, 0),
            grows: 0,
            is_growing: false,
            left: STEP,
            stuck: None,
            rounds: 0,
        };
        game.food = game.free_cell(rng);
        game
    }

    /// Where the next dot can be. The snake never fills the space, so there always is one.
    fn free_cell(&self, rng: &mut Rng) -> Place {
        loop {
            let place = (rng.i32(0..GRID.0), rng.i32(0..GRID.1));
            if !self.body.contains(&place) {
                return place;
            }
        }
    }

    /// The free cells next to `place`. The one that the end leaves is free.
    fn neighbours(&self, place: Place) -> impl Iterator<Item = Place> {
        let around = [(1, 0), (0, 1), (-1, 0), (0, -1)];
        around
            .into_iter()
            .map(move |(x, y)| (place.0 + x, place.1 + y))
            .filter(|&(x, y)| (0..GRID.0).contains(&x) && (0..GRID.1).contains(&y))
            .filter(|place| {
                !self
                    .body
                    .iter()
                    .take(self.body.len() - 1)
                    .any(|own| own == place)
            })
    }

    /// The cells it can get to from `start`, the closest first, each with its way there from `start`: the number of the cell before it.
    fn reached(&self, start: Place) -> Vec<(Place, usize)> {
        let mut reached = vec![(start, 0)];
        let mut next = 0;
        while let Some(&(place, _)) = reached.get(next) {
            for neighbour in self.neighbours(place) {
                if reached.iter().all(|(known, _)| *known != neighbour) {
                    reached.push((neighbour, next));
                }
            }
            next += 1;
        }
        reached
    }

    /// The first step of the shortest way to the dot, or else to where it has the most space.
    fn next(&self) -> Option<Place> {
        let reached = self.reached(self.body[0]);
        if let Some(mut number) = reached.iter().position(|(place, _)| *place == self.food) {
            while reached[number].1 != 0 {
                number = reached[number].1;
            }
            return Some(reached[number].0);
        }
        self.neighbours(self.body[0])
            .max_by_key(|&place| self.reached(place).len())
    }

    fn step(&mut self, rng: &mut Rng) {
        let Some(next) = self.next() else {
            self.stuck = Some(PAUSE);
            return;
        };
        self.is_growing = self.grows > 0;
        if self.is_growing {
            self.grows -= 1;
        } else {
            self.body.pop_back();
        }
        self.body.push_front(next);
        if next == self.food {
            self.grows += GROWTH;
            self.food = self.free_cell(rng);
        }
    }

    /// Its head, between the last cell and the next.
    fn head(&self) -> Vector2 {
        let way = 1.0 - self.left / STEP;
        seen(self.body[1]).lerp(seen(self.body[0]), way.clamp(0.0, 1.0))
    }
}

fn seen(place: Place) -> Vector2 {
    cell(MIDDLE, CELL, GRID, place)
}

impl Game for Snake {
    fn go_on(&mut self, delta: f32, rng: &mut Rng) -> bool {
        if let Some(left) = &mut self.stuck {
            *left -= delta.min(LONGEST);
            if *left <= 0.0 {
                *self = Self {
                    rounds: self.rounds + 1,
                    ..Self::new(rng)
                };
            }
            return true;
        }
        for _ in 0..steps(&mut self.left, delta, STEP) {
            if self.stuck.is_none() {
                self.step(rng);
            }
        }
        if self.stuck.is_some() {
            // It has arrived in its last cell.
            self.left = 0.0;
        }
        true
    }

    fn picture(&self) -> Picture {
        let mut picture = edge();
        let last = self.body.len() - 1;
        // Its end stays where it is while it grows.
        let way = if self.is_growing {
            1.0
        } else {
            1.0 - self.left / STEP
        };
        let end = seen(self.body[last]).lerp(seen(self.body[last - 1]), way.clamp(0.0, 1.0));
        let between = self.body.range(1..last).map(|&place| seen(place));
        let points: Vec<Vector2> = std::iter::once(self.head())
            .chain(between)
            .chain([end])
            .collect();
        let light = if self.stuck.is_some() { DIM } else { BRIGHT };
        picture.extend(path(&points, WIDTH, light, (0.5, 0.9)));
        picture.push(dot(seen(self.food), WIDTH, NORMAL, (0.9, 1.0)));
        picture
    }

    fn focus(&self) -> Vector2 {
        self.head()
    }

    fn rounds(&self) -> u32 {
        self.rounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_grows_and_moves_without_jumps() {
        let mut rng = Rng::with_seed(2);
        let mut game = Snake::new(&mut rng);
        let mut longest = 0;
        for _ in 0..30 * 120 {
            let before = (game.head(), game.stuck.is_some());
            game.go_on(1.0 / 30.0, &mut rng);
            let way = before.0.distance_to(game.head());
            assert!(before.1 || way < 0.6 * CELL, "{way}");
            longest = longest.max(game.body.len());
            let own = game.body.iter().skip(1).take(game.body.len() - 2);
            assert!(own.into_iter().all(|place| *place != game.body[0]));
        }
        assert!(longest > 20, "{longest}");
    }
}
