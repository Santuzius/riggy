//! The pictures Riggy projects. They consist of glowing strokes, and most of them are different every time: code, diagrams and windows whose text nobody can read. Without Godot's nodes, so that tests can look at them.

mod chart;
mod code;
mod dialog;
mod flow;
mod network;
pub mod signs;
pub mod strokes;
mod tree;

use fastrand::Rng;
use godot::prelude::Vector2;

/// How far a picture reaches from its middle at most, so that it stays on the glass dome in front of the camera. The dome of `riggy.glb` has a radius of 0.392; seen from the front that is 1.06 in the units of the pictures. The rest is for users who are a little beside the middle, since the pictures are drawn on the glass for them (`dome.gdshaderinc`).
pub const DOME: f32 = 0.95;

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

impl Stroke {
    /// How far it reaches from the middle of the picture.
    fn reach(&self) -> f32 {
        self.from.length().max(self.to.length()) + self.width / 2.0
    }

    /// The same stroke in a smaller or larger picture.
    fn scaled(self, scale: f32) -> Self {
        Self {
            from: self.from * scale,
            to: self.to * scale,
            width: self.width * scale,
            ..self
        }
    }
}

pub type Picture = Vec<Stroke>;

/// The picture, made smaller if it would reach beyond the dome.
fn fitted(picture: Picture) -> Picture {
    let reach = picture.iter().map(Stroke::reach).fold(DOME, f32::max);
    picture
        .into_iter()
        .map(|stroke| stroke.scaled(DOME / reach))
        .collect()
}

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
        fitted(match self {
            Self::Code => code::picture(rng),
            Self::Tree => tree::picture(rng),
            Self::Network => network::picture(rng),
            Self::Flow => flow::picture(rng),
            Self::Dialog => dialog::picture(rng),
            Self::Chart => chart::picture(rng),
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::signs::{clock, plan, question, ring, sheet, small, tick};
    use super::*;

    pub fn check(picture: &Picture, name: &str) {
        assert!(
            (3..220).contains(&picture.len()) || name.ends_with("tick"),
            "{name}"
        );
        for stroke in picture {
            let reach = stroke.reach();
            assert!(reach < DOME + 1e-4, "{name} reaches {reach}");
            let (start, end) = stroke.drawn;
            let in_time = 0.0 <= start && start <= end && end <= 1.001;
            assert!(in_time, "{name} is drawn from {start} to {end}");
            assert!((0.0..=1.0).contains(&stroke.light), "{name}");
        }
    }

    #[test]
    fn every_picture_stays_in_the_dome_and_in_time() {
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
        check(&clock(), "clock");
        for sign in [question(), sheet(), tick(), clock()] {
            check(&small(sign), "small tick");
        }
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
