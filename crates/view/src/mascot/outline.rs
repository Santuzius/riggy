//! Riggy's outline: only it takes clicks, not the empty parts of the window.

use std::time::{Duration, Instant};

use godot::classes::{BitMap, Image};
use godot::prelude::*;

/// How often the outline is adapted to Riggy's movements.
const INTERVAL: Duration = Duration::from_millis(500);
/// It is calculated from a picture this many times smaller, and is this many of its pixels wider.
const SCALE: i32 = 4;
const MARGIN: i32 = 3;

#[derive(Default)]
pub struct Outline {
    /// Around the middle of the window, for the size 1.
    points: Vec<Vector2>,
    taken: Option<Instant>,
}

impl Outline {
    /// It does not fit any more.
    pub fn forget(&mut self) {
        self.taken = None;
    }

    pub fn is_due(&self) -> bool {
        self.taken.is_none_or(|time| time.elapsed() > INTERVAL)
    }

    /// Takes the outline from a picture of the window that shows Riggy in this size.
    pub fn take(&mut self, mut picture: Gd<Image>, riggy: f32) {
        self.taken = Some(Instant::now());
        let size = picture.get_size() / SCALE;
        if size.x < 1 || size.y < 1 {
            return;
        }
        picture.resize(size.x, size.y);
        let mut covered = BitMap::new_gd();
        covered.create_from_image_alpha(&picture);
        let whole = Rect2i::new(Vector2i::ZERO, size);
        covered.grow_mask(MARGIN, whole);
        let shapes = covered.opaque_to_polygons(whole);
        if let Some(outline) = shapes.iter_shared().max_by_key(PackedVector2Array::len) {
            let middle = Vector2::new(size.x as f32, size.y as f32) / 2.0;
            let scale = SCALE as f32 / riggy;
            let points = outline.as_slice().iter();
            self.points = points.map(|&point| (point - middle) * scale).collect();
        }
    }

    pub fn points(&self) -> &[Vector2] {
        &self.points
    }
}
