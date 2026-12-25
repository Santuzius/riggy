//! The surfaces of the monitors: what the mouse points at, and where the camera sees one of them best. Without Godot's nodes, so that tests can look at it.

use godot::prelude::*;

use super::ride::{Pose, RIM};

/// The surface of a monitor: a rectangle around its origin that shows along +z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub place: Transform3D,
    pub size: Vector2,
}

impl Surface {
    /// How far a ray goes until it meets the front of the surface. `along` has the length 1.
    pub fn distance(&self, from: Vector3, along: Vector3) -> Option<f32> {
        let (at, distance) = self.meeting(from, along)?;
        let inside = at.x.clamp(0.0, 1.0) == at.x && at.y.clamp(0.0, 1.0) == at.y;
        inside.then_some(distance)
    }

    /// The point of the picture that a ray meets, from 0 to 1 to the right and down. Beside the picture it goes on beyond that.
    pub fn point(&self, from: Vector3, along: Vector3) -> Option<Vector2> {
        Some(self.meeting(from, along)?.0)
    }

    fn meeting(&self, from: Vector3, along: Vector3) -> Option<(Vector2, f32)> {
        let to_surface = self.place.affine_inverse();
        let start = to_surface * from;
        let way = to_surface.basis * along;
        if start.z <= 0.0 || way.z >= 0.0 {
            return None;
        }
        let distance = -start.z / way.z;
        let hit = start + way * distance;
        let at = Vector2::new(hit.x / self.size.x + 0.5, 0.5 - hit.y / self.size.y);
        Some((at, distance))
    }

    pub fn corners(&self) -> [Vector3; 4] {
        let half = self.size / 2.0;
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            .map(|(x, y)| self.place * Vector3::new(x * half.x, y * half.y, 0.0))
    }

    /// Where a camera sees nothing but this surface. `opening` is its vertical angle in degrees, `format` the width of the picture divided by its height.
    pub fn view(&self, opening: f32, format: f32) -> Pose {
        let half = (opening.to_radians() / 2.0).tan();
        let height = self.size.y.max(self.size.x / format);
        let distance = RIM * height / 2.0 / half;
        let mut pose = Pose::of(self.place, opening);
        pose.position += self.place.basis.col_c().normalized() * distance;
        pose
    }
}

/// The number of the surface that a ray meets first.
pub fn first_hit(surfaces: &[Surface], from: Vector3, along: Vector3) -> Option<usize> {
    surfaces
        .iter()
        .enumerate()
        .filter_map(|(number, surface)| Some((number, surface.distance(from, along)?)))
        .min_by(|(_, one), (_, other)| one.total_cmp(other))
        .map(|(number, _)| number)
}

#[cfg(test)]
pub mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    /// A monitor of 1.6 x 0.9 m on a wall to the right.
    pub(in crate::room) fn on_the_right() -> Surface {
        let looks_left = Basis::from_axis_angle(Vector3::UP, -FRAC_PI_2);
        Surface {
            place: Transform3D::new(looks_left, Vector3::new(3.0, 1.5, 0.0)),
            size: Vector2::new(1.6, 0.9),
        }
    }

    #[test]
    fn the_mouse_finds_the_closest_monitor_from_its_front_only() {
        let near = on_the_right();
        let mut far = near;
        far.place.origin.x += 1.0;
        let eye = Vector3::new(0.0, 1.5, 0.0);
        let right = Vector3::RIGHT;
        assert_eq!(first_hit(&[far, near], eye, right), Some(1));
        assert_eq!(first_hit(&[far, near], eye, -right), None);
        assert_eq!(near.distance(eye + Vector3::UP * 0.44, right), Some(3.0));
        assert_eq!(near.distance(eye + Vector3::UP * 0.46, right), None);
        assert_eq!(near.distance(eye + Vector3::BACK * 0.81, right), None);
        assert_eq!(near.distance(eye + right * 6.0, -right), None);
        // The left edge of its picture is at the front of the room, from where it is seen.
        let at = near.point(eye + Vector3::FORWARD * 0.4 + Vector3::UP * 0.45, right);
        assert!(at.unwrap().distance_to(Vector2::new(0.25, 0.0)) < 1e-4);
        let beside = near.point(eye + Vector3::BACK * 1.6, right).unwrap();
        assert!((beside.x - 1.5).abs() < 1e-4);
    }

    #[test]
    fn a_monitor_fits_into_windows_of_every_format() {
        let monitor = on_the_right();
        for format in [16.0 / 9.0, 4.0 / 3.0, 9.0 / 16.0] {
            let pose = monitor.view(44.0, format);
            let to_camera = pose.transform().affine_inverse();
            let half = (22.0_f32).to_radians().tan();
            let mut widest = 0.0_f32;
            for (x, y) in [(-0.8, -0.45), (0.8, 0.45)] {
                let corner = to_camera * (monitor.place * Vector3::new(x, y, 0.0));
                assert!(corner.z < 0.0);
                let (x, y) = (
                    corner.x / -corner.z / half / format,
                    corner.y / -corner.z / half,
                );
                widest = widest.max(x.abs()).max(y.abs());
            }
            assert!((0.9..1.0).contains(&widest), "{format}: {widest}");
        }
    }
}
