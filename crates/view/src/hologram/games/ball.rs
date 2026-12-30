//! A ball between two paddles. Now and then one of them misses it.

use fastrand::Rng;
use godot::prelude::Vector2;

use super::super::pictures::Picture;
use super::super::pictures::strokes::{BRIGHT, DIM, FINE, at, between, dot, stroke};
use super::{Game, HALF, LONGEST, MIDDLE, edge};

const BALL: f32 = 0.09;
/// Half the height of a paddle, its width and how far it is from the middle.
const PADDLE: f32 = 0.11;
const PADDLE_WIDTH: f32 = 0.05;
const PADDLE_AT: f32 = 0.7;
/// How fast a paddle can move.
const PADDLE_SPEED: f32 = 1.6;
/// How far the paddle that waits goes along with the ball, from 0 to 1.
const ALONG: f32 = 0.45;
/// How far a paddle aims beside the ball at most. It misses from about 0.155 on.
const ERROR: f32 = 0.18;

/// The ball at the start, how much faster each hit makes it, and its limit.
const SPEED: f32 = 1.15;
const FASTER: f32 = 1.07;
const FASTEST: f32 = 2.1;
/// How steep it flies at most, and how much steeper it gets at the end of a paddle.
const STEEPEST: f32 = 1.2;
const TURN: f32 = 0.9;

/// Seconds until the next ball comes.
const PAUSE: f32 = 0.45;

/// All places count from the middle of the space.
pub struct Ball {
    place: Vector2,
    speed: Vector2,
    /// How high the paddles are, left and right.
    paddles: [f32; 2],
    /// How far beside the ball the next paddle aims.
    error: f32,
    /// Seconds until the ball flies; until then it is not seen.
    pause: f32,
    rounds: u32,
}

impl Ball {
    pub fn new(rng: &mut Rng) -> Self {
        let mut game = Self {
            place: Vector2::ZERO,
            speed: Vector2::ZERO,
            paddles: [0.0, 0.0],
            error: 0.0,
            pause: 0.0,
            rounds: 0,
        };
        game.serve(rng);
        game.pause = 0.0;
        game
    }

    fn serve(&mut self, rng: &mut Rng) {
        let side = if rng.bool() { 1.0 } else { -1.0 };
        self.place = at(0.0, between(rng, -0.2, 0.2));
        self.speed = at(side, between(rng, -0.6, 0.6)).normalized() * SPEED;
        self.error = between(rng, -0.1, 0.1);
        self.pause = PAUSE;
    }

    fn move_paddles(&mut self, delta: f32) {
        for (paddle, side) in self.paddles.iter_mut().zip([-1.0, 1.0]) {
            // The other one stays closer to the middle.
            let goal = if self.speed.x * side > 0.0 {
                self.place.y + self.error
            } else {
                self.place.y * ALONG
            };
            let limit = HALF.y - PADDLE - 0.04;
            let way = goal.clamp(-limit, limit) - *paddle;
            let most = PADDLE_SPEED * delta;
            *paddle += way.clamp(-most, most);
        }
    }
}

impl Game for Ball {
    fn go_on(&mut self, delta: f32, rng: &mut Rng) -> bool {
        let delta = delta.min(LONGEST);
        self.move_paddles(delta);
        if self.pause > 0.0 {
            self.pause -= delta;
            return true;
        }
        let before = self.place.x.abs();
        self.place += self.speed * delta;
        let wall = HALF.y - BALL / 2.0;
        if self.place.y.abs() > wall {
            self.place.y = self.place.y.clamp(-wall, wall);
            self.speed.y = -self.place.y.signum() * self.speed.y.abs();
        }
        let paddle = PADDLE_AT - (PADDLE_WIDTH + BALL) / 2.0;
        if before <= paddle && self.place.x.abs() > paddle && self.place.x * self.speed.x > 0.0 {
            let side = usize::from(self.place.x > 0.0);
            let beside = self.place.y - self.paddles[side];
            if beside.abs() < PADDLE + BALL / 2.0 {
                let speed = (self.speed.length() * FASTER).min(FASTEST);
                let steep = self.speed.y / self.speed.x.abs() + TURN * beside / PADDLE;
                let steep = steep.clamp(-STEEPEST, STEEPEST);
                self.speed = at(-self.speed.x.signum(), steep).normalized() * speed;
                self.place.x = self.place.x.signum() * paddle;
                self.error = between(rng, -ERROR, ERROR);
            }
        } else if self.place.x.abs() > HALF.x - BALL / 2.0 {
            self.serve(rng);
            self.rounds += 1;
        }
        true
    }

    fn picture(&self) -> Picture {
        const DASHES: u8 = 7;
        let mut picture = edge();
        for dash in 0..DASHES {
            let part = (f32::from(dash) + 0.5) / f32::from(DASHES);
            let middle = MIDDLE + at(0.0, HALF.y * (2.0 * part - 1.0));
            let half = at(0.0, 0.022);
            let drawn = (0.6 * part, 0.6 * part + 0.1);
            picture.push(stroke(middle - half, middle + half, FINE, DIM, drawn));
        }
        for (paddle, side) in self.paddles.iter().zip([-1.0, 1.0]) {
            let middle = MIDDLE + at(side * PADDLE_AT, *paddle);
            let half = at(0.0, PADDLE - PADDLE_WIDTH / 2.0);
            let ends = (middle - half, middle + half);
            picture.push(stroke(ends.0, ends.1, PADDLE_WIDTH, BRIGHT, (0.6, 0.8)));
        }
        if self.pause <= 0.0 {
            picture.push(dot(MIDDLE + self.place, BALL, BRIGHT, (0.8, 1.0)));
        }
        picture
    }

    fn focus(&self) -> Vector2 {
        MIDDLE + self.place
    }

    fn rounds(&self) -> u32 {
        self.rounds
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn most_balls_are_hit_and_some_are_missed() {
        let mut rng = Rng::with_seed(1);
        let mut game = Ball::new(&mut rng);
        let (mut hits, mut misses) = (0, 0);
        for _ in 0..30 * 600 {
            let (speed, pause) = (game.speed, game.pause);
            game.go_on(1.0 / 30.0, &mut rng);
            if game.pause > pause {
                misses += 1;
            } else if speed.x * game.speed.x < 0.0 {
                hits += 1;
            }
        }
        assert!(misses > 10 && hits > 2 * misses, "{hits} : {misses}");
    }
}
