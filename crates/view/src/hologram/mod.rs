//! What Riggy's hologram shows and when: the ring, the turning ring while something loads, or a picture.

pub mod pictures;
pub mod projection;

use fastrand::Rng;
use riggy_domain::agent::AgentState;

use self::pictures::{Picture, Work, signs};

/// How long it takes to draw the ring, in seconds.
const RING_DRAWN: f32 = 0.5;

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
    /// What the agent does; the pictures belong to it.
    state: Option<AgentState>,
    speaking: bool,
    shown: Shown,
    /// What is seen from now on, until it is taken.
    fresh: Option<Picture>,
    work: Work,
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
            state: None,
            speaking: false,
            shown: Shown::Ring,
            fresh: Some(signs::ring()),
            work: Work::Chart,
            left: f32::INFINITY,
            age: 0.0,
            drawing: RING_DRAWN,
        }
    }

    /// Shows what belongs to the state. While Riggy speaks that is the ring, which follows the voice.
    pub fn show(&mut self, state: Option<AgentState>, speaking: bool) {
        if (state, speaking) == (self.state, self.speaking) {
            return;
        }
        (self.state, self.speaking) = (state, speaking);
        if speaking || state.is_none() {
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

    pub fn shown(&self) -> Shown {
        self.shown
    }

    /// How much of the picture is drawn, from 0 to 1.
    pub fn drawn(&self) -> f32 {
        (self.age / self.drawing).min(1.0)
    }

    /// Lets time pass. Returns the picture that is seen from now on when it changes; the ring is one, too.
    pub fn after(&mut self, delta: f32) -> Option<Picture> {
        self.age += delta;
        self.left -= delta;
        if self.left <= 0.0 {
            match self.shown {
                Shown::Loading => self.fresh = self.next_picture(),
                Shown::Picture => self.load(),
                Shown::Ring => {}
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
        self.shown = Shown::Loading;
        self.left = 0.08 + 1.4 * self.rng.f32().powi(3);
    }

    fn next_picture(&mut self) -> Option<Picture> {
        let state = self.state?;
        self.shown = Shown::Picture;
        self.age = 0.0;
        self.left = f32::INFINITY;
        let rng = &mut self.rng;
        let (picture, drawing) = match state {
            AgentState::Working => {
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
            AgentState::Question => (signs::question(), 0.6),
            AgentState::Plan => (signs::plan(rng), 1.6),
            AgentState::Done => (signs::tick(), 0.4),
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
        hologram.show(Some(AgentState::Working), false);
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
        let mut minute = |state, speaking| {
            hologram.show(state, speaking);
            let new = |_: &i32| hologram.after(FRAME).is_some_and(|new| new.len() != ring);
            let pictures = (0..1800).filter(new).count();
            (pictures, hologram.shown())
        };
        let question = Some(AgentState::Question);
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(question, false), (0, Shown::Picture));
        assert_eq!(minute(question, true), (0, Shown::Ring));
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(None, false), (0, Shown::Ring));
    }
}
