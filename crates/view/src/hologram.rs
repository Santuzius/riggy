//! What Riggy's hologram shows and when: the ring, the turning ring while something loads, or a picture.

use fastrand::Rng;
use riggy_domain::agent::AgentState;

use crate::pictures::{self, Picture, Work};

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
            work: Work::Chart,
            left: f32::INFINITY,
            age: 0.0,
            drawing: 1.0,
        }
    }

    /// Shows what belongs to the state. While Riggy speaks that is the ring, which follows the voice.
    pub fn show(&mut self, state: Option<AgentState>, speaking: bool) {
        if (state, speaking) == (self.state, self.speaking) {
            return;
        }
        (self.state, self.speaking) = (state, speaking);
        if speaking || state.is_none() {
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

    /// Lets time pass. Returns a picture when a new one appears.
    pub fn after(&mut self, delta: f32) -> Option<Picture> {
        self.age += delta;
        self.left -= delta;
        if self.left > 0.0 {
            return None;
        }
        match self.shown {
            Shown::Loading => self.next_picture(),
            Shown::Picture => {
                self.load();
                None
            }
            Shown::Ring => None,
        }
    }

    /// Mostly it takes only a moment, sometimes longer.
    fn load(&mut self) {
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
            AgentState::Question => (pictures::question(), 0.6),
            AgentState::Plan => (pictures::plan(rng), 1.6),
            AgentState::Done => (pictures::tick(), 0.4),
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
            pictures += u8::from(hologram.after(FRAME).is_some());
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
        let mut minute = |state, speaking| {
            hologram.show(state, speaking);
            let pictures = (0..1800).filter(|_| hologram.after(FRAME).is_some());
            (pictures.count(), hologram.shown())
        };
        let question = Some(AgentState::Question);
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(question, false), (0, Shown::Picture));
        assert_eq!(minute(question, true), (0, Shown::Ring));
        assert_eq!(minute(question, false), (1, Shown::Picture));
        assert_eq!(minute(None, false), (0, Shown::Ring));
    }
}
