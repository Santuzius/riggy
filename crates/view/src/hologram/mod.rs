//! What Riggy's hologram shows and when: the ring, the turning ring while something loads, a picture or a game.

mod games;
pub mod pictures;
pub mod projection;
mod shares;

use fastrand::Rng;
use godot::prelude::Vector2;
use riggy_domain::agent::AgentState;

use crate::avatar::Act;

use self::games::{Game, Kind};
use self::pictures::{Picture, Work, signs};

/// How long it takes to draw the ring, in seconds.
const RING_DRAWN: f32 = 0.5;
/// How long it takes until a game begins, and after how long the next one may come, in seconds, at least and at most. Before that the round is played to its end, which seldom takes more than another minute.
const GAME_DRAWN: f32 = 0.8;
const GAMES: (f32, f32) = (60.0, 120.0);

/// What is seen at one moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    Ring,
    /// The ring turns until the next picture is there.
    Loading,
    Picture,
}

pub struct Hologram {
    rng: Rng,
    /// What Riggy does; the pictures belong to it.
    act: Act,
    speaking: bool,
    shown: Shown,
    /// What is seen from now on, until it is taken.
    fresh: Option<Picture>,
    work: Work,
    /// The game that is shown, and which one was last.
    game: Option<Box<dyn Game>>,
    played: Option<Kind>,
    /// Seconds until something else is shown.
    left: f32,
    /// Seconds since the picture appeared, and how many of them it takes to draw it.
    age: f32,
    drawing: f32,
}

impl Hologram {
    pub fn new(rng: Rng) -> Self {
        Self {
            rng,
            act: Act::Idle,
            speaking: false,
            shown: Shown::Ring,
            fresh: Some(signs::ring()),
            work: Work::Chart,
            game: None,
            played: None,
            left: f32::INFINITY,
            age: 0.0,
            drawing: RING_DRAWN,
        }
    }

    /// Shows what belongs to what Riggy does. While Riggy speaks that is the ring, which follows the voice.
    pub fn show(&mut self, act: Act, speaking: bool) {
        if (act, speaking) == (self.act, self.speaking) {
            return;
        }
        (self.act, self.speaking) = (act, speaking);
        if speaking || act == Act::Idle {
            self.game = None;
            // A ring that is already there only stops to turn.
            if self.shown == Shown::Picture {
                self.fresh = Some(signs::ring());
                (self.age, self.drawing) = (0.0, RING_DRAWN);
            }
            self.shown = Shown::Ring;
            self.left = f32::INFINITY;
        } else {
            self.load();
        }
    }

    /// Whether the whole ring is there and does not turn.
    pub fn is_ring(&self) -> bool {
        self.shown == Shown::Ring && self.drawn() >= 1.0
    }

    pub fn shown(&self) -> Shown {
        self.shown
    }

    /// How much of the picture is drawn, from 0 to 1.
    pub fn drawn(&self) -> f32 {
        (self.age / self.drawing).min(1.0)
    }

    /// Where in the picture something happens that Riggy looks at.
    pub fn focus(&self) -> Option<Vector2> {
        self.game.as_ref().map(|game| game.focus())
    }

    /// Lets time pass. Returns the picture that is seen from now on when it changes; the ring is one, too.
    pub fn after(&mut self, delta: f32) -> Option<Picture> {
        self.age += delta;
        self.left -= delta;
        // Whatever is no game can end at any time.
        let mut can_end = true;
        if let Some(game) = &mut self.game {
            let rounds = game.rounds();
            if self.age > self.drawing && game.go_on(delta, &mut self.rng) {
                self.fresh = Some(game.picture());
            }
            can_end = game.rounds() > rounds;
        }
        if self.left <= 0.0 {
            match self.shown {
                Shown::Loading => self.fresh = self.next_picture(),
                Shown::Picture if can_end => self.load(),
                Shown::Picture | Shown::Ring => {}
            }
        }
        self.fresh.take()
    }

    /// Mostly it takes only a moment, sometimes longer.
    fn load(&mut self) {
        if self.shown == Shown::Picture {
            // There is no time to draw it.
            self.fresh = Some(signs::ring());
            self.age = self.drawing;
        }
        self.game = None;
        self.shown = Shown::Loading;
        self.left = 0.08 + 1.4 * self.rng.f32().powi(3);
    }

    fn next_picture(&mut self) -> Option<Picture> {
        self.shown = Shown::Picture;
        self.age = 0.0;
        self.left = f32::INFINITY;
        let rng = &mut self.rng;
        let (picture, drawing) = match self.act {
            Act::Idle => return None,
            Act::Plays => {
                let kind = Kind::after(self.played, rng);
                let game = kind.start(rng);
                let picture = game.picture();
                (self.game, self.played) = (Some(game), Some(kind));
                self.left = GAMES.0 + (GAMES.1 - GAMES.0) * rng.f32();
                (picture, GAME_DRAWN)
            }
            Act::Shows(AgentState::Working) => {
                self.work = self.work.next(rng);
                self.left = if self.work == Work::Code {
                    4.0 + 6.0 * rng.f32()
                } else {
                    2.5 + 3.5 * rng.f32()
                };
                // Code is written for most of the time, the rest appears faster.
                let part = if self.work == Work::Code { 0.8 } else { 0.35 };
                (self.work.picture(rng), part * self.left)
            }
            Act::Shows(AgentState::Waiting) => (signs::clock(), 0.9),
            Act::Shows(AgentState::Question) => (signs::question(), 0.6),
            Act::Shows(AgentState::Plan) => (signs::plan(rng), 1.6),
            Act::Shows(AgentState::Done) => (signs::tick(), 0.4),
        };
        self.drawing = drawing;
        Some(picture)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: f32 = 1.0 / 30.0;

    #[test]
    fn work_is_a_slideshow_with_loading_in_between() {
        let mut hologram = Hologram::new(Rng::with_seed(3));
        hologram.show(Act::Shows(AgentState::Working), false);
        let mut pictures = 0;
        let mut loading = 0.0;
        for _ in 0..(120.0 / FRAME) as usize {
            let new = hologram.after(FRAME).is_some();
            pictures += u8::from(new && hologram.shown() == Shown::Picture);
            if hologram.shown() == Shown::Loading {
                loading += FRAME;
            } else if loading > 0.0 {
                assert!((0.05..1.6).contains(&loading));
                loading = 0.0;
            }
        }
        assert!((12..40).contains(&pictures), "{pictures}");
    }

    #[test]
    fn a_sign_stays_until_riggy_speaks_and_comes_back_afterwards() {
        let mut hologram = Hologram::new(Rng::with_seed(3));
        let ring = signs::ring().len();
        let mut minute = |act, speaking| {
            hologram.show(act, speaking);
            let new = |_: &i32| hologram.after(FRAME).is_some_and(|new| new.len() != ring);
            let pictures = (0..1800).filter(new).count();
            (pictures, hologram.shown())
        };
        let question = Act::Shows(AgentState::Question);
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(question, false), (0, Shown::Picture));
        assert_eq!(minute(question, true), (0, Shown::Ring));
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(Act::Idle, false), (0, Shown::Ring));
    }

    #[test]
    fn a_picture_needs_half_a_second_to_become_the_ring() {
        let mut hologram = Hologram::new(Rng::with_seed(3));
        let mut seconds = |act| {
            hologram.show(act, false);
            let frames = (0..90).position(|_| {
                hologram.after(FRAME);
                hologram.is_ring()
            });
            frames.map(|frames| frames as f32 * FRAME)
        };
        seconds(Act::Idle);
        assert_eq!(seconds(Act::Shows(AgentState::Done)), None);
        let drawn = seconds(Act::Idle).unwrap();
        assert!((0.4..0.6).contains(&drawn), "{drawn}");
        // A ring that is there already needs no time.
        assert_eq!(seconds(Act::Idle), Some(0.0));
    }

    #[test]
    fn games_last_for_minutes_until_a_round_ends_or_riggy_speaks() {
        let mut hologram = Hologram::new(Rng::with_seed(3));
        hologram.show(Act::Plays, false);
        let mut lengths = Vec::new();
        let mut length = 0.0;
        for _ in 0..(3600.0 / FRAME) as usize {
            hologram.after(FRAME);
            assert_eq!(
                hologram.focus().is_some(),
                hologram.shown() == Shown::Picture
            );
            if hologram.game.is_some() {
                length += FRAME;
            } else if length > 0.0 {
                lengths.push(length);
                length = 0.0;
            }
        }
        let long = lengths.iter().filter(|&&length| length > 180.0).count();
        assert!(lengths.iter().all(|&length| length > 60.0), "{lengths:?}");
        assert!(lengths.len() > 20 && long < 5, "{lengths:?}");
        hologram.show(Act::Plays, true);
        hologram.after(FRAME);
        assert_eq!((hologram.shown(), hologram.focus()), (Shown::Ring, None));
    }
}
