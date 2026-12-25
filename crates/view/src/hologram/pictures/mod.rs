//! The pictures Riggy projects. They consist of glowing strokes, and most of them are different every time: code, diagrams and windows whose text nobody can read. Without Godot's nodes, so that tests can look at them.

mod chart;
mod code;
mod dialog;
mod flow;
mod network;
pub mod signs;
mod strokes;
mod tree;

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
            Self::Code => code::picture(rng),
            Self::Tree => tree::picture(rng),
            Self::Network => network::picture(rng),
            Self::Flow => flow::picture(rng),
            Self::Dialog => dialog::picture(rng),
            Self::Chart => chart::picture(rng),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::signs::{plan, question, ring, tick};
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
