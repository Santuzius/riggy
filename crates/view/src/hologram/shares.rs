//! Which projector draws which part of a picture.
//!
//! Three projectors sit in a ring that turns while the camera focuses. The picture stands still, and each of them always draws a third of it: the pieces are lined up by their direction from the middle, and the line is cut into three parts of the same length, those that suit the places of the projectors best. When the ring turns, the cuts move along the line, and one piece after the other goes over to the next projector.

use std::f32::consts::TAU;

use godot::prelude::Vector2;

use crate::avatar::camera::TURN;

pub const PROJECTORS: usize = 3;

/// How finely the way of the ring is looked at.
const STEPS: u8 = 64;

/// What a projector has to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Job {
    pub piece: usize,
    pub projector: usize,
    /// From which focus of the camera to which, from 0 to 1.
    pub focus: (f32, f32),
}

/// The jobs for pieces with these middles and lengths. `angles` are the directions of the projectors against the clock while the ring is in the middle of its way, each a third of a turn after the one before.
pub fn jobs(pieces: &[(Vector2, f32)], angles: [f32; PROJECTORS]) -> Vec<Job> {
    let line = Line::of(pieces);
    // Where the first part of the line begins for each focus. It only ever moves forwards.
    let starts: Vec<f32> = (0..=STEPS)
        .map(|step| {
            let turned = TURN * (f32::from(step) / f32::from(STEPS) - 0.5);
            let places = angles
                .iter()
                .zip([0.0, 1.0, 2.0])
                .map(|(angle, number)| line.place(angle + turned) - number / PROJECTORS as f32);
            places.sum::<f32>() / PROJECTORS as f32
        })
        .collect();
    let mut jobs = Vec::new();
    for (piece, &place) in line.places.iter().enumerate() {
        // The number of the projector, a multiple of three aside: each is in the middle of its part.
        let part = |start: f32| ((place - start) * PROJECTORS as f32 + 0.5).floor();
        let mut now = part(starts[0]);
        let mut since = 0.0;
        for (step, ends) in starts.windows(2).enumerate() {
            while part(ends[1]) < now {
                let handover = place - (now - 0.5) / PROJECTORS as f32;
                let way = ((handover - ends[0]) / (ends[1] - ends[0])).clamp(0.0, 1.0);
                let until = (step as f32 + way) / f32::from(STEPS);
                jobs.push(job(piece, now, (since, until)));
                (now, since) = (now - 1.0, until);
            }
        }
        jobs.push(job(piece, now, (since, 1.0)));
    }
    jobs
}

fn job(piece: usize, part: f32, focus: (f32, f32)) -> Job {
    Job {
        piece,
        projector: part.rem_euclid(PROJECTORS as f32) as usize % PROJECTORS,
        focus,
    }
}

/// The pieces of a picture in a row, as long as 1 together.
struct Line {
    /// The directions of the pieces from 0 to a whole turn, in order, and how much of the picture lies before the middle of each.
    known: Vec<(f32, f32)>,
    /// The same for the pieces as they are given.
    places: Vec<f32>,
}

impl Line {
    fn of(pieces: &[(Vector2, f32)]) -> Self {
        let angle = |piece: usize| pieces[piece].0.y.atan2(pieces[piece].0.x).rem_euclid(TAU);
        let mut order: Vec<usize> = (0..pieces.len()).collect();
        order.sort_by(|&a, &b| angle(a).total_cmp(&angle(b)));
        let whole: f32 = pieces.iter().map(|piece| piece.1).sum();
        let mut places = vec![0.0; pieces.len()];
        let mut before = 0.0;
        let known = order.into_iter().map(|piece| {
            let length = pieces[piece].1 / whole;
            places[piece] = before + length / 2.0;
            before += length;
            (angle(piece), places[piece])
        });
        Self {
            known: known.collect(),
            places,
        }
    }

    /// How much of the picture lies before this direction. Goes on beyond a whole turn.
    fn place(&self, angle: f32) -> f32 {
        let turns = (angle / TAU).floor();
        let angle = angle - turns * TAU;
        let (Some(&first), Some(&last)) = (self.known.first(), self.known.last()) else {
            return turns;
        };
        let next = self.known.partition_point(|known| known.0 <= angle);
        let before = next.checked_sub(1).map(|index| self.known[index]);
        let before = before.unwrap_or((last.0 - TAU, last.1 - 1.0));
        let after = self.known.get(next).copied();
        let after = after.unwrap_or((first.0 + TAU, first.1 + 1.0));
        let part = (angle - before.0) / (after.0 - before.0).max(1e-6);
        turns + before.1 + (after.1 - before.1) * part
    }
}

#[cfg(test)]
mod tests {
    use fastrand::Rng;

    use super::*;

    const ANGLES: [f32; PROJECTORS] = [-TAU / 4.0, TAU / 12.0, TAU * 5.0 / 12.0];

    fn scattered(rng: &mut Rng, count: usize) -> Vec<(Vector2, f32)> {
        let mut place = || 2.0 * rng.f32() - 1.0;
        let middles: Vec<Vector2> = (0..count).map(|_| Vector2::new(place(), place())).collect();
        middles
            .into_iter()
            .map(|middle| (middle, 0.02 + 0.03 * rng.f32()))
            .collect()
    }

    #[test]
    fn each_projector_draws_a_third_and_every_piece_is_drawn_once() {
        let mut rng = Rng::with_seed(4);
        for _ in 0..50 {
            let pieces = scattered(&mut rng, 120);
            let whole: f32 = pieces.iter().map(|piece| piece.1).sum();
            let jobs = jobs(&pieces, ANGLES);
            for focus in [0.003, 0.2, 0.46, 0.7, 0.997] {
                let mut drawn = vec![0; pieces.len()];
                let mut shares = [0.0; PROJECTORS];
                for job in &jobs {
                    if job.focus.0 <= focus && focus < job.focus.1 {
                        drawn[job.piece] += 1;
                        shares[job.projector] += pieces[job.piece].1 / whole;
                    }
                }
                assert!(drawn.iter().all(|&times| times == 1));
                for share in shares {
                    assert!((share - 1.0 / 3.0).abs() < 0.02, "{shares:?} at {focus}");
                }
            }
        }
    }

    #[test]
    fn a_projector_draws_what_is_next_to_it() {
        let ring: Vec<(Vector2, f32)> = (0..90_u8)
            .map(|step| (Vector2::from_angle(f32::from(step) / 90.0 * TAU), 0.07))
            .collect();
        for job in jobs(&ring, ANGLES) {
            for focus in [job.focus.0, job.focus.1] {
                let projector = ANGLES[job.projector] + TURN * (focus - 0.5);
                let away = Vector2::from_angle(projector).angle_to(ring[job.piece].0);
                assert!(away.abs() < TAU / 6.0 + 0.05, "{away}");
            }
        }
    }

    #[test]
    fn a_picture_of_one_piece_has_its_jobs_too() {
        assert!(jobs(&[], ANGLES).is_empty());
        let jobs = jobs(&[(Vector2::ZERO, 0.1)], ANGLES);
        assert_eq!(jobs.first().map(|job| job.focus.0), Some(0.0));
        assert_eq!(jobs.last().map(|job| job.focus.1), Some(1.0));
    }
}
