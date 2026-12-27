//! Blocks that fall and pile up. Full rows disappear.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::super::pictures::Picture;
use super::super::pictures::strokes::{BRIGHT, DIM, FINE, NORMAL, at, dot, path};
use super::{Game, cell, steps};

type Block = [(i32, i32); 4];

const GRID: (i32, i32) = (8, 12);
/// A little below the middle, clear of the upper lid.
const MIDDLE: Vector2 = Vector2::new(0.0, -0.065);
const CELL: f32 = 0.11;
const WIDTH: f32 = 0.085;
/// Seconds for one row down.
const STEP: f32 = 0.085;
/// Steps for which a full row shines before it disappears, and a full pile before the next game.
const SHINES: u32 = 4;
const PAUSE: u32 = 10;

/// The cells of each block, from its lower left corner.
const BLOCKS: [Block; 7] = [
    [(0, 0), (1, 0), (2, 0), (3, 0)],
    [(0, 0), (1, 0), (0, 1), (1, 1)],
    [(0, 0), (1, 0), (2, 0), (1, 1)],
    [(0, 0), (1, 0), (2, 0), (0, 1)],
    [(0, 0), (1, 0), (2, 0), (2, 1)],
    [(0, 0), (1, 0), (1, 1), (2, 1)],
    [(1, 0), (2, 0), (0, 1), (1, 1)],
];

pub struct Blocks {
    /// The rows from below, with the cells that are filled.
    pile: Vec<[bool; GRID.0 as usize]>,
    block: Block,
    place: (i32, i32),
    /// The block as it is to land, and in which column.
    goal: (Block, i32),
    left: f32,
    /// Steps until the full rows, or the whole full pile, disappear.
    shines: u32,
    is_over: bool,
    rounds: u32,
}

impl Blocks {
    pub fn new(rng: &mut Rng) -> Self {
        let mut game = Self {
            pile: vec![[false; GRID.0 as usize]; GRID.1 as usize],
            block: BLOCKS[0],
            place: (0, 0),
            goal: (BLOCKS[0], 0),
            left: STEP,
            shines: 0,
            is_over: false,
            rounds: 0,
        };
        game.start_block(rng);
        game
    }

    fn start_block(&mut self, rng: &mut Rng) {
        self.block = BLOCKS[rng.usize(..BLOCKS.len())];
        let (width, height) = size(&self.block);
        self.place = ((GRID.0 - width) / 2, GRID.1 - height);
        self.is_over = !self.fits(&self.block, self.place);
        if self.is_over {
            self.shines = PAUSE;
        } else {
            self.goal = self.best();
        }
    }

    fn fits(&self, block: &Block, place: (i32, i32)) -> bool {
        block.iter().all(|&(x, y)| {
            let (x, y) = (x + place.0, y + place.1);
            let is_inside = (0..GRID.0).contains(&x) && (0..GRID.1).contains(&y);
            is_inside && !self.pile[y as usize][x as usize]
        })
    }

    /// The turned block and the column where it lands best: low, with full rows, few holes and an even top. The weights are those of [Yiyuan Lee](https://codemyroad.wordpress.com/2013/04/14/tetris-ai-the-near-perfect-player/).
    fn best(&self) -> (Block, i32) {
        let mut best = (f32::NEG_INFINITY, (self.block, self.place.0));
        let mut block = self.block;
        for _ in 0..4 {
            let (width, height) = size(&block);
            for column in 0..=GRID.0 - width {
                let mut row = GRID.1 - height;
                if !self.fits(&block, (column, row)) {
                    continue;
                }
                while self.fits(&block, (column, row - 1)) {
                    row -= 1;
                }
                let value = self.value(&block, (column, row));
                if value > best.0 {
                    best = (value, (block, column));
                }
            }
            block = turned(&block);
        }
        best.1
    }

    /// How good the pile is with the block at this place.
    fn value(&self, block: &Block, place: (i32, i32)) -> f32 {
        let mut pile = self.pile.clone();
        fill(&mut pile, block, place);
        let full = pile
            .iter()
            .filter(|row| row.iter().all(|&cell| cell))
            .count();
        let (mut heights, mut holes) = (Vec::new(), 0);
        for column in 0..GRID.0 as usize {
            let top = pile.iter().rposition(|row| row[column]);
            let height = top.map_or(0, |top| top + 1);
            holes += pile[..height].iter().filter(|row| !row[column]).count();
            heights.push(height as f32);
        }
        let uneven: f32 = heights.windows(2).map(|two| (two[0] - two[1]).abs()).sum();
        let high: f32 = heights.iter().sum();
        0.76 * full as f32 - 0.51 * high - 0.36 * holes as f32 - 0.18 * uneven
    }

    fn step(&mut self, rng: &mut Rng) {
        if self.shines > 0 {
            self.shines -= 1;
            if self.shines == 0 {
                if self.is_over {
                    *self = Self {
                        rounds: self.rounds + 1,
                        ..Self::new(rng)
                    };
                    return;
                }
                self.pile.retain(|row| !row.iter().all(|&cell| cell));
                self.pile.resize(GRID.1 as usize, [false; GRID.0 as usize]);
                self.start_block(rng);
            }
            return;
        }
        let (block, column) = self.goal;
        // First it falls a little, then it turns, then it moves to its column.
        let has_fallen = self.place.1 + size(&self.block).1 < GRID.1;
        let turned = (self.place.0.min(GRID.0 - size(&block).0), self.place.1);
        if has_fallen && self.block != block && self.fits(&block, turned) {
            (self.block, self.place) = (block, turned);
        } else if has_fallen {
            let aside = (
                self.place.0 + (column - self.place.0).signum(),
                self.place.1,
            );
            if self.fits(&self.block, aside) {
                self.place = aside;
            }
        }
        let below = (self.place.0, self.place.1 - 1);
        if self.fits(&self.block, below) {
            self.place = below;
            return;
        }
        fill(&mut self.pile, &self.block, self.place);
        if self.pile.iter().any(|row| row.iter().all(|&cell| cell)) {
            self.shines = SHINES;
        } else {
            self.start_block(rng);
        }
    }

    fn falls(&self) -> bool {
        self.shines == 0
    }
}

fn fill(pile: &mut [[bool; GRID.0 as usize]], block: &Block, place: (i32, i32)) {
    for (x, y) in block {
        pile[(y + place.1) as usize][(x + place.0) as usize] = true;
    }
}

/// The columns and rows it takes.
fn size(block: &Block) -> (i32, i32) {
    block.iter().fold((0, 0), |(width, height), &(x, y)| {
        (width.max(x + 1), height.max(y + 1))
    })
}

/// The block turned by a quarter to the left.
fn turned(block: &Block) -> Block {
    let height = size(block).1;
    block.map(|(x, y)| (height - 1 - y, x))
}

fn seen(place: (i32, i32)) -> Vector2 {
    cell(MIDDLE, CELL, GRID, place)
}

impl Game for Blocks {
    fn go_on(&mut self, delta: f32, rng: &mut Rng) -> bool {
        let over = steps(&mut self.left, delta, STEP);
        for _ in 0..over {
            self.step(rng);
        }
        over > 0
    }

    fn picture(&self) -> Picture {
        let half = at(GRID.0 as f32, GRID.1 as f32) * CELL / 2.0 + at(0.03, 0.02);
        let mut picture = path(
            &[at(-half.x, half.y), -half, at(half.x, -half.y), half].map(|corner| MIDDLE + corner),
            FINE,
            DIM,
            (0.0, 0.6),
        );
        for (row, cells) in (0..).zip(&self.pile) {
            let is_full = cells.iter().all(|&cell| cell);
            let light = if is_full { BRIGHT } else { NORMAL };
            for (column, _) in (0..).zip(cells).filter(|(_, is_filled)| **is_filled) {
                picture.push(dot(seen((column, row)), WIDTH, light, (0.6, 0.9)));
            }
        }
        if self.falls() {
            picture.extend(self.block.iter().map(|&(x, y)| {
                let place = seen((x + self.place.0, y + self.place.1));
                dot(place, WIDTH, BRIGHT, (0.9, 1.0))
            }));
        }
        picture
    }

    fn focus(&self) -> Vector2 {
        seen(self.place)
    }

    fn rounds(&self) -> u32 {
        self.rounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_turns_bring_a_block_back() {
        for block in BLOCKS {
            let mut around = block;
            for _ in 0..4 {
                around = turned(&around);
            }
            assert_eq!(around, block);
        }
    }

    #[test]
    fn full_rows_disappear_and_the_pile_is_seldom_full() {
        let mut rng = Rng::with_seed(4);
        let mut game = Blocks::new(&mut rng);
        let (mut rows, mut lost, mut before) = (0, 0, 0);
        for _ in 0..30 * 120 {
            game.go_on(1.0 / 30.0, &mut rng);
            rows += u32::from(game.shines > before && !game.is_over);
            lost += u32::from(game.shines > before && game.is_over);
            before = game.shines;
        }
        assert!(rows > 20 && lost < 6, "{rows} rows, {lost} lost");
    }
}
