//! How far the eyelids can close without covering what the hologram shows. Their animations know nothing of it.

use godot::prelude::{Vector2, Vector3};

use crate::hologram::pictures::Picture;

/// The flat picture that the user seems to see: its size, and how far it is in front of the middle of the body. `dome.gdshaderinc` knows the same numbers.
const SCALE: f32 = 0.36;
const FLAT: f32 = 0.56;
/// The eye of the user in front of Riggy. How far away it is hardly matters.
const EYE: f32 = 6.0;

/// The air between a picture and an eyelid, in the units of the pictures.
const AIR: f32 = 0.08;
/// Closing by one radian more is as good as looking from this many radians less from the side of the eyelid.
const SLANT: f32 = 0.35;

/// How far an eyelid can turn, in radians, from open to closed, and how finely that is looked at.
const OPEN: f32 = -0.3;
const CLOSED: f32 = 0.6;
const STEPS: usize = 90;
/// The picture is looked at in columns.
const COLUMNS: usize = 40;
const COLUMN: f32 = 2.0 / COLUMNS as f32;

/// Everything about an eyelid is seen from its own side: up is away from the middle, and turning closes it.
#[derive(Default)]
pub struct Lid {
    /// How far away from the middle its edge is in each column, for each step on its way to closed.
    edges: Vec<[f32; COLUMNS]>,
}

impl Lid {
    /// The upper lid with these corners, or the lower one with their heights turned upside down.
    pub fn of(corners: &[Vector3]) -> Self {
        let edges = (0..=STEPS).map(|step| {
            let (sin, cos) = angle(step).sin_cos();
            let mut edge = [f32::INFINITY; COLUMNS];
            for corner in corners {
                let height = corner.y * cos - corner.z * sin;
                let depth = corner.y * sin + corner.z * cos;
                if depth < 0.2 {
                    continue;
                }
                let seen = (EYE - FLAT) / (EYE - depth) / SCALE;
                // Between two corners the edge goes on.
                for column in columns(corner.x * seen, 1.5 * COLUMN) {
                    edge[column] = edge[column].min(height * seen);
                }
            }
            edge
        });
        Self {
            edges: edges.collect(),
        }
    }

    /// How far it can close, seen straight from the front.
    pub fn limit(&self, picture: &Picture, is_upper: bool) -> f32 {
        let side = if is_upper { 1.0 } else { -1.0 };
        let mut tops = [f32::NEG_INFINITY; COLUMNS];
        for stroke in picture {
            let steps = (stroke.from.distance_to(stroke.to) / COLUMN).ceil();
            for step in 0..=steps as u32 {
                let place: Vector2 = stroke.from.lerp(stroke.to, step as f32 / steps.max(1.0));
                for column in columns(place.x, stroke.width / 2.0) {
                    tops[column] = tops[column].max(side * place.y + stroke.width / 2.0);
                }
            }
        }
        let is_clear = |edge: &[f32; COLUMNS]| {
            let mut both = edge.iter().zip(tops);
            both.all(|(&edge, top)| top < 0.0 || edge > top + AIR)
        };
        let step = self.edges.iter().rposition(is_clear).unwrap_or(0);
        angle(step)
    }
}

/// How far an eyelid with this limit can close when Riggy is seen from this many radians towards the side of the eyelid.
pub fn seen_from(limit: f32, angle: f32) -> f32 {
    limit - SLANT * angle
}

fn angle(step: usize) -> f32 {
    OPEN + (CLOSED - OPEN) * step as f32 / STEPS as f32
}

/// The columns that lie at most this far from `x`.
fn columns(x: f32, reach: f32) -> std::ops::Range<usize> {
    let column = |x: f32| ((x + 1.0) / COLUMN).clamp(0.0, COLUMNS as f32);
    column(x - reach).floor() as usize..column(x + reach).ceil() as usize
}

#[cfg(test)]
mod tests {
    use fastrand::Rng;

    use super::*;
    use crate::hologram::pictures::{Work, signs};

    /// An eyelid with the edge that the one of `riggy.glb` has in its middle.
    fn lid() -> Lid {
        let corners: Vec<Vector3> = (-40..=40_i8)
            .map(|step| Vector3::new(f32::from(step) / 50.0, 0.482, 0.707))
            .collect();
        Lid::of(&corners)
    }

    #[test]
    fn it_stops_before_the_picture() {
        let lid = lid();
        let mut rng = Rng::with_seed(2);
        let work = [
            Work::Code,
            Work::Tree,
            Work::Network,
            Work::Flow,
            Work::Dialog,
            Work::Chart,
        ];
        let pictures = work.map(|work| work.picture(&mut rng));
        for picture in pictures.iter().chain(&[signs::ring(), signs::question()]) {
            for is_upper in [true, false] {
                let side = if is_upper { 1.0 } else { -1.0 };
                let limit = lid.limit(picture, is_upper);
                assert!((0.05..0.6).contains(&limit), "{limit}");
                let (sin, cos) = limit.sin_cos();
                let (height, depth) = (0.482 * cos - 0.707 * sin, 0.482 * sin + 0.707 * cos);
                let edge = height * (EYE - FLAT) / (EYE - depth) / SCALE;
                let tops = picture.iter().map(|stroke| {
                    (side * stroke.from.y).max(side * stroke.to.y) + stroke.width / 2.0
                });
                let top = tops.fold(0.0, f32::max);
                assert!((AIR..AIR + 0.04).contains(&(edge - top)), "{edge} {top}");
            }
        }
    }

    #[test]
    fn nothing_stops_it_without_a_picture() {
        assert!((lid().limit(&Vec::new(), true) - CLOSED).abs() < 1e-3);
    }
}
