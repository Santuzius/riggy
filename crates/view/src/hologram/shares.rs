//! Which projector draws which part of a picture.
//!
//! Three projectors sit in a ring that turns while the camera focuses. Each of them has the third of the circle around it, up to halfway to its neighbours, and draws only what lies there. The thirds turn with the ring and the picture stands still, so a piece goes over to the next projector when the border between the two passes it.

use std::f32::consts::TAU;

use godot::prelude::Vector2;

use crate::avatar::camera::TURN;

pub const PROJECTORS: usize = 3;

/// The part of the circle that belongs to one projector.
const THIRD: f32 = TAU / PROJECTORS as f32;

/// What a projector has to draw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Job {
    pub piece: usize,
    pub projector: usize,
    /// From which focus of the camera to which, from 0 to 1.
    pub focus: (f32, f32),
}

/// The jobs for pieces with these middles. `angles` are the directions of the projectors against the clock while the ring is in the middle of its way, each a third of a turn after the one before.
pub fn jobs(middles: &[Vector2], angles: [f32; PROJECTORS]) -> Vec<Job> {
    let mut jobs = Vec::new();
    for (piece, middle) in middles.iter().enumerate() {
        // How far the piece is from the start of the first third while the camera looks at the closest, in thirds. It only ever falls while the ring turns.
        let place = (middle.angle() - angles[0] + TURN / 2.0) / THIRD + 0.5;
        let turn = TURN / THIRD;
        let mut now = place.floor();
        let mut since = 0.0;
        // The start of its third reaches the piece.
        while (place - now) / turn < 1.0 {
            let until = (place - now) / turn;
            jobs.push(job(piece, now, (since, until)));
            (now, since) = (now - 1.0, until);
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

#[cfg(test)]
mod tests {
    use fastrand::Rng;

    use super::*;

    const ANGLES: [f32; PROJECTORS] = [-TAU / 4.0, TAU / 12.0, TAU * 5.0 / 12.0];

    /// The projectors that draw this piece at this focus.
    fn drawing(jobs: &[Job], piece: usize, focus: f32) -> Vec<usize> {
        jobs.iter()
            .filter(|job| job.piece == piece && job.focus.0 <= focus && focus < job.focus.1)
            .map(|job| job.projector)
            .collect()
    }

    #[test]
    fn a_projector_draws_what_lies_in_its_third_and_nothing_else() {
        let mut rng = Rng::with_seed(4);
        let mut place = || 2.0 * rng.f32() - 1.0;
        let middles: Vec<Vector2> = (0..500).map(|_| Vector2::new(place(), place())).collect();
        let jobs = jobs(&middles, ANGLES);
        for focus in [0.003, 0.2, 0.46, 0.7, 0.997] {
            for (piece, middle) in middles.iter().enumerate() {
                let drawing = drawing(&jobs, piece, focus);
                let [projector] = drawing[..] else {
                    panic!("{drawing:?} draw {middle} at {focus}");
                };
                let direction = Vector2::from_angle(ANGLES[projector] + TURN * (focus - 0.5));
                let away = direction.angle_to(*middle);
                assert!(away.abs() < THIRD / 2.0 + 0.001, "{away} at {focus}");
            }
        }
    }

    #[test]
    fn a_picture_of_one_piece_has_its_jobs_too() {
        assert!(jobs(&[], ANGLES).is_empty());
        let jobs = jobs(&[Vector2::ZERO], ANGLES);
        assert_eq!(jobs.first().map(|job| job.focus.0), Some(0.0));
        assert_eq!(jobs.last().map(|job| job.focus.1), Some(1.0));
    }
}
