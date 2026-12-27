//! What the main hologram consists of: the meshes of a picture and of the light that projects it.

use godot::classes::ArrayMesh;
use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::prelude::*;

use super::pictures::{Picture, Stroke};
use super::shares::{self, PROJECTORS};

/// How far the light of a stroke reaches beyond it; the shader knows the same number.
const GLOW: f32 = 0.09;

/// How much the strokes share the light of the projector: 0 gives all of it to each, 1 divides it.
const SHARING: f32 = 0.5;

/// A stroke gets a corner at least this often, so that it can follow the glass.
const BENDS: f32 = 0.25;
/// How long the pieces are that the projectors share, and how many of them a picture has at most, about.
const PIECE: f32 = 0.05;
const PIECES: f32 = 400.0;

/// The picture as `picture.gdshader` draws it: a row of rectangles per stroke, with enough space for its glow.
pub fn picture(picture: &Picture) -> Gd<ArrayMesh> {
    let mut points = PackedVector3Array::new();
    let mut places = PackedVector2Array::new();
    let mut sizes = PackedVector2Array::new();
    let mut times = PackedColorArray::new();
    let mut corners = PackedInt32Array::new();
    for stroke in picture {
        let way = stroke.to - stroke.from;
        let length = way.length();
        let along = way.try_normalized().unwrap_or(Vector2::RIGHT);
        let across = Vector2::new(-along.y, along.x);
        let margin = stroke.width / 2.0 + GLOW;
        // Where another stroke goes on, both end at the line that halves the corner.
        let start = |y: f32| {
            let bend = stroke.joined.0;
            bend.map_or(-margin, |angle| y * (angle / 2.0).tan())
        };
        let end = |y: f32| {
            let bend = stroke.joined.1;
            length + bend.map_or(margin, |angle| -y * (angle / 2.0).tan())
        };
        let bends = (length / BENDS).ceil().max(1.0) as u16;
        for bend in 0..=bends {
            let next = points.len() as i32;
            for y in [-margin, margin] {
                let x = start(y) + (end(y) - start(y)) * f32::from(bend) / f32::from(bends);
                let point = stroke.from + along * x + across * y;
                points.push(Vector3::new(point.x, point.y, 0.0));
                places.push(Vector2::new(x, y));
                sizes.push(Vector2::new(length, stroke.width));
                times.push(Color::from_rgba(
                    stroke.drawn.0,
                    stroke.drawn.1,
                    stroke.light,
                    f32::from(u8::from(stroke.flows)),
                ));
            }
            if bend > 0 {
                corners.extend([-2, 0, 1, -2, 1, -1].map(|corner| next + corner));
            }
        }
    }
    mesh(&[
        (ArrayType::VERTEX, points.to_variant()),
        (ArrayType::TEX_UV, places.to_variant()),
        (ArrayType::TEX_UV2, sizes.to_variant()),
        (ArrayType::COLOR, times.to_variant()),
        (ArrayType::INDEX, corners.to_variant()),
    ])
}

/// The light on its way to the picture as `rays.gdshader` draws it: a triangle per piece of a stroke and projector that draws it. The projectors are there while their ring is in the middle of its way.
pub fn rays(picture: &Picture, projectors: [Vector3; PROJECTORS]) -> Gd<ArrayMesh> {
    // The more strokes share the light, the weaker each ray is, but not as much as it would be in reality.
    let whole: f32 = picture.iter().map(|stroke| stroke.light).sum();
    let share = whole.max(1.0).powf(-SHARING);
    let pieces = pieces(picture);
    let middles: Vec<(Vector2, f32)> = pieces
        .iter()
        .map(|piece| ((piece.from + piece.to) / 2.0, piece.length()))
        .collect();
    let angles = projectors.map(|projector| projector.y.atan2(projector.x));
    let mut points = PackedVector3Array::new();
    let mut places = PackedVector2Array::new();
    let mut lights = PackedVector2Array::new();
    let mut times = PackedColorArray::new();
    for job in shares::jobs(&middles, angles) {
        let piece = &pieces[job.piece];
        let projector = projectors[job.projector];
        let (from, to, part) = piece.seen_from(Vector2::new(projector.x, projector.y));
        for (point, place, along) in [
            (projector, Vector2::ZERO, 0.0),
            (
                Vector3::new(from.x, from.y, 0.0),
                Vector2::DOWN,
                piece.along.0,
            ),
            (Vector3::new(to.x, to.y, 0.0), Vector2::ONE, piece.along.1),
        ] {
            points.push(point);
            places.push(place);
            lights.push(Vector2::new(piece.stroke.light * share * part, along));
            times.push(Color::from_rgba(
                piece.stroke.drawn.0,
                piece.stroke.drawn.1,
                job.focus.0,
                job.focus.1,
            ));
        }
    }
    mesh(&[
        (ArrayType::VERTEX, points.to_variant()),
        (ArrayType::TEX_UV, places.to_variant()),
        (ArrayType::TEX_UV2, lights.to_variant()),
        (ArrayType::COLOR, times.to_variant()),
    ])
}

/// A part of a stroke that one projector draws at a time.
struct Piece<'a> {
    stroke: &'a Stroke,
    /// Where it begins and ends along the stroke, from 0 to 1.
    along: (f32, f32),
    from: Vector2,
    to: Vector2,
}

impl Piece<'_> {
    /// A dot is as long as it is wide.
    fn length(&self) -> f32 {
        if self.stroke.from == self.stroke.to {
            self.stroke.width
        } else {
            self.from.distance_to(self.to)
        }
    }

    /// Its two sides for a projector at this place, and how much of the light of its stroke it gets. It is at least as wide as the stroke; what its neighbours cover too is lit by all of them together. A stroke that points to the projector is seen by its end.
    fn seen_from(&self, projector: Vector2) -> (Vector2, Vector2, f32) {
        let width = self.stroke.width;
        let middle = (self.from + self.to) / 2.0;
        let across = (middle - projector).orthogonal().try_normalized();
        let across = across.unwrap_or(Vector2::RIGHT);
        let seen = (self.to - self.from).dot(across);
        if seen.abs() >= width {
            return (self.from, self.to, 1.0);
        }
        let half = across * width.copysign(seen) / 2.0;
        let stroke = self.stroke.from.distance_to(self.stroke.to).max(width);
        // The end of a stroke with others before and behind it is seldom seen.
        let is_seen = match self.stroke.joined {
            (Some(_), Some(_)) => 0.1,
            _ => 1.0,
        };
        let part = (seen.abs() / width).max(is_seen * self.length() / stroke);
        (middle - half, middle + half, part)
    }
}

fn pieces(picture: &Picture) -> Vec<Piece<'_>> {
    let length = |stroke: &Stroke| stroke.from.distance_to(stroke.to);
    let whole: f32 = picture.iter().map(length).sum();
    let longest = PIECE.max(whole / PIECES);
    let pieces = picture.iter().flat_map(|stroke| {
        let count = (length(stroke) / longest).ceil().max(1.0) as u16;
        (0..count).map(move |number| {
            let place = |number: u16| f32::from(number) / f32::from(count);
            let along = (place(number), place(number + 1));
            Piece {
                stroke,
                along,
                from: stroke.from.lerp(stroke.to, along.0),
                to: stroke.from.lerp(stroke.to, along.1),
            }
        })
    });
    pieces.collect()
}

fn mesh(values: &[(ArrayType, Variant)]) -> Gd<ArrayMesh> {
    let mut arrays = VarArray::new();
    arrays.resize(ArrayType::MAX.ord() as usize, &Variant::nil());
    for (kind, values) in values {
        arrays.set(kind.ord() as usize, values);
    }
    let mut mesh = ArrayMesh::new_gd();
    mesh.add_surface_from_arrays(PrimitiveType::TRIANGLES, &arrays);
    mesh
}
