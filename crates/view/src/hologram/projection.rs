//! What the main hologram consists of: the meshes of a picture and of the light that projects it.

use godot::classes::ArrayMesh;
use godot::classes::mesh::{ArrayType, PrimitiveType};
use godot::prelude::*;

use super::pictures::Picture;

/// How far the light of a stroke reaches beyond it; the shader knows the same number.
const GLOW: f32 = 0.09;

/// How much the strokes share the light of the projector: 0 gives all of it to each, 1 divides it.
const SHARING: f32 = 0.5;

/// The picture as `picture.gdshader` draws it: a rectangle per stroke, with enough space for its glow.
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
        let first = points.len() as i32;
        // Where another stroke goes on, both end at the line that halves the corner.
        let start = |y: f32| {
            let bend = stroke.joined.0;
            bend.map_or(-margin, |angle| y * (angle / 2.0).tan())
        };
        let end = |y: f32| {
            let bend = stroke.joined.1;
            length + bend.map_or(margin, |angle| -y * (angle / 2.0).tan())
        };
        for (x, y) in [
            (start(-margin), -margin),
            (end(-margin), -margin),
            (end(margin), margin),
            (start(margin), margin),
        ] {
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
        corners.extend([0, 1, 2, 0, 2, 3].map(|corner| first + corner));
    }
    mesh(&[
        (ArrayType::VERTEX, points.to_variant()),
        (ArrayType::TEX_UV, places.to_variant()),
        (ArrayType::TEX_UV2, sizes.to_variant()),
        (ArrayType::COLOR, times.to_variant()),
        (ArrayType::INDEX, corners.to_variant()),
    ])
}

/// The light on its way from the projector to the picture as `rays.gdshader` draws it: a triangle per stroke. They are seen from the projector.
pub fn rays(picture: &Picture, projector: Vector3) -> Gd<ArrayMesh> {
    // The more strokes share the light, the weaker each ray is, but not as much as it would be in reality.
    let whole: f32 = picture.iter().map(|stroke| stroke.light).sum();
    let share = whole.max(1.0).powf(-SHARING);
    let seen_from = Vector2::new(projector.x, projector.y);
    let mut points = PackedVector3Array::new();
    let mut places = PackedVector2Array::new();
    let mut lights = PackedVector2Array::new();
    let mut times = PackedColorArray::new();
    for stroke in picture {
        let middle = (stroke.from + stroke.to) / 2.0;
        let across = (middle - seen_from).orthogonal().try_normalized();
        let across = across.unwrap_or(Vector2::RIGHT);
        let (mut from, mut to) = (stroke.from, stroke.to);
        // A dot, or a line that points to the projector, still is as wide as its stroke.
        if (to - from).dot(across).abs() < stroke.width {
            let half = across * stroke.width / 2.0;
            (from, to) = (middle - half, middle + half);
        }
        for (point, place) in [
            (projector, Vector2::ZERO),
            (Vector3::new(from.x, from.y, 0.0), Vector2::new(0.0, 1.0)),
            (Vector3::new(to.x, to.y, 0.0), Vector2::new(1.0, 1.0)),
        ] {
            points.push(point - projector);
            places.push(place);
            lights.push(Vector2::new(stroke.light * share, 0.0));
            times.push(Color::from_rgba(stroke.drawn.0, stroke.drawn.1, 0.0, 1.0));
        }
    }
    mesh(&[
        (ArrayType::VERTEX, points.to_variant()),
        (ArrayType::TEX_UV, places.to_variant()),
        (ArrayType::TEX_UV2, lights.to_variant()),
        (ArrayType::COLOR, times.to_variant()),
    ])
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
