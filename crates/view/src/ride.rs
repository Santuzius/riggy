//! How the camera of a room rides to a monitor and back, how it zooms in, and what the mouse points at. Without Godot's nodes, so that tests can look at it.

use godot::prelude::*;

use crate::motion::Glide;

/// How fast the camera rides: most of the way takes `4 / RIDE_RATE` seconds.
const RIDE_RATE: f32 = 4.2;

/// How much larger than a monitor the view in front of it is.
const RIM: f32 = 1.06;

/// Where a camera is, where it looks and how much it sees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vector3,
    pub rotation: Quaternion,
    /// The vertical angle of the picture in degrees.
    pub opening: f32,
}

impl Pose {
    pub fn of(place: Transform3D, opening: f32) -> Self {
        Self {
            position: place.origin,
            rotation: place.basis.orthonormalized().get_quaternion(),
            opening,
        }
    }

    /// Turns and zooms from the same place until the picture just holds all of these points, but never sees more than now. `format` is the width of the picture divided by its height.
    pub fn close_to(self, points: &[Vector3], format: f32) -> Self {
        let mut pose = self;
        let mut half = Vector2::ZERO;
        // After a turn the points lie a little differently in the picture, so the middle is found in a few steps.
        for _ in 0..4 {
            let to_camera = pose.transform().affine_inverse();
            let seen = points.iter().map(|&point| to_camera * point);
            let seen = seen.map(|point| Vector2::new(point.x, point.y) / -point.z);
            let Some((low, high)) = seen.fold(None, |ends: Option<(Vector2, Vector2)>, at| {
                let (low, high) = ends.unwrap_or((at, at));
                Some((low.coord_min(at), high.coord_max(at)))
            }) else {
                return self;
            };
            half = (high - low) / 2.0;
            let middle = (low + high) / 2.0;
            let along = pose.transform().basis * Vector3::new(middle.x, middle.y, -1.0);
            // Stays level, as the overview is.
            let side = Basis::from_axis_angle(Vector3::UP, (-along.x).atan2(-along.z));
            let up = along.y.atan2(Vector2::new(along.x, along.z).length());
            pose.rotation = (side * Basis::from_axis_angle(Vector3::RIGHT, up)).get_quaternion();
        }
        let half = half.y.max(half.x / format) * RIM;
        pose.opening = (2.0 * half.atan().to_degrees()).min(self.opening);
        pose
    }

    /// The way from here to there, `part` from 0 to 1.
    pub fn towards(self, there: Self, part: f32) -> Self {
        Self {
            position: self.position.lerp(there.position, part),
            rotation: self.rotation.slerp(there.rotation, part),
            opening: self.opening + (there.opening - self.opening) * part,
        }
    }

    pub fn transform(self) -> Transform3D {
        Transform3D::new(Basis::from_quaternion(self.rotation), self.position)
    }
}

/// The way of the camera. It can get another goal at any time and never jerks.
#[derive(Clone, Copy, Debug)]
pub struct Ride {
    goal: Pose,
    position: [Glide; 3],
    /// The parts of a quaternion that is only as long as 1 when it rests.
    rotation: [Glide; 4],
    opening: Glide,
}

impl Ride {
    pub fn at(pose: Pose) -> Self {
        let Quaternion { x, y, z, w } = pose.rotation;
        Self {
            goal: pose,
            position: pose.position.to_array().map(Glide::at),
            rotation: [x, y, z, w].map(Glide::at),
            opening: Glide::at(pose.opening),
        }
    }

    pub fn head_for(&mut self, goal: Pose) {
        // The same rotation has two quaternions. The closer one saves a detour.
        let closer = if self.pose().rotation.dot(goal.rotation) < 0.0 {
            -goal.rotation
        } else {
            goal.rotation
        };
        self.goal = Pose {
            rotation: closer,
            ..goal
        };
    }

    pub fn go_on(&mut self, delta: f32) {
        let Quaternion { x, y, z, w } = self.goal.rotation;
        let towards = |glide: &mut Glide, goal: f32| *glide = glide.towards(goal, RIDE_RATE, delta);
        for (glide, goal) in self.position.iter_mut().zip(self.goal.position.to_array()) {
            towards(glide, goal);
        }
        for (glide, goal) in self.rotation.iter_mut().zip([x, y, z, w]) {
            towards(glide, goal);
        }
        towards(&mut self.opening, self.goal.opening);
    }

    pub fn pose(&self) -> Pose {
        let [x, y, z, w] = self.rotation.map(|glide| glide.place);
        Pose {
            position: Vector3::from_array(self.position.map(|glide| glide.place)),
            rotation: Quaternion::new(x, y, z, w).normalized(),
            opening: self.opening.place,
        }
    }

    /// It has arrived, as far as anyone can see.
    pub fn rests(&self) -> bool {
        let pose = self.pose();
        pose.position.distance_to(self.goal.position) < 1e-3
            && pose.rotation.angle_to(self.goal.rotation) < 1e-3
            && (pose.opening - self.goal.opening).abs() < 0.02
    }
}

/// The surface of a monitor: a rectangle around its origin that shows along +z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    pub place: Transform3D,
    pub size: Vector2,
}

impl Surface {
    /// How far a ray goes until it meets the front of the surface. `along` has the length 1.
    pub fn distance(&self, from: Vector3, along: Vector3) -> Option<f32> {
        let to_surface = self.place.affine_inverse();
        let start = to_surface * from;
        let way = to_surface.basis * along;
        if start.z <= 0.0 || way.z >= 0.0 {
            return None;
        }
        let distance = -start.z / way.z;
        let hit = start + way * distance;
        let inside = hit.x.abs() <= self.size.x / 2.0 && hit.y.abs() <= self.size.y / 2.0;
        inside.then_some(distance)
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

/// Whether a ray meets a ball in front of it. `along` has the length 1.
pub fn hits_ball(from: Vector3, along: Vector3, middle: Vector3, radius: f32) -> bool {
    let way = middle - from;
    let ahead = way.dot(along);
    ahead > 0.0 && (way - along * ahead).length() <= radius
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    /// A monitor of 1.6 x 0.9 m on a wall to the right.
    fn on_the_right() -> Surface {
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
    }

    #[test]
    fn the_mouse_hits_a_ball_only_inside_its_outline() {
        let eye = Vector3::new(0.0, 1.0, 0.0);
        let middle = Vector3::new(4.0, 1.0, 0.0);
        let towards = |y: f32| Vector3::new(4.0, y, 0.0).normalized();
        assert!(hits_ball(eye, towards(0.0), middle, 0.5));
        assert!(hits_ball(eye, towards(0.49), middle, 0.5));
        assert!(!hits_ball(eye, towards(0.52), middle, 0.5));
        assert!(!hits_ball(eye, -towards(0.0), middle, 0.5));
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

    #[test]
    fn the_closest_picture_just_holds_what_it_should() {
        let start = Pose::of(Transform3D::IDENTITY, 60.0);
        let points = [
            Vector3::new(0.5, -0.4, -6.0),
            Vector3::new(2.5, 1.2, -8.0),
            Vector3::new(2.0, 0.3, -5.0),
        ];
        for format in [2.4, 16.0 / 9.0, 1.0] {
            let pose = start.close_to(&points, format);
            assert_eq!(pose.position, start.position);
            assert!(pose.opening < start.opening);
            let half = (pose.opening / 2.0).to_radians().tan();
            let to_camera = pose.transform().affine_inverse();
            let widest = points.map(|point| {
                let point = to_camera * point;
                (point.x.abs() / format).max(point.y.abs()) / -point.z / half
            });
            let widest = widest.into_iter().fold(0.0, f32::max);
            assert!((0.9..1.0).contains(&widest), "{format}: {widest}");
        }
        // Too much for a narrow window: it sees no more than before.
        assert_eq!(start.close_to(&points, 0.1).opening, 60.0);
        assert_eq!(start.close_to(&[], 1.0), start);
    }

    #[test]
    fn a_ride_arrives_smoothly_also_with_a_new_goal() {
        let start = Pose::of(Transform3D::IDENTITY, 44.0);
        let goal = on_the_right().view(44.0, 1.8);
        let mut ride = Ride::at(start);
        let (mut before, mut speed) = (start.position, 0.0_f32);
        for picture in 0..400 {
            ride.head_for(if (30..60).contains(&picture) {
                start
            } else {
                goal
            });
            ride.go_on(1.0 / 60.0);
            let now = ride.pose().position;
            let next = now.distance_to(before) * 60.0;
            // No jerk: the speed never jumps.
            assert!((next - speed).abs() < 0.8, "{picture}: {speed} {next}");
            (before, speed) = (now, next);
        }
        assert!(ride.rests());
        assert!(ride.pose().position.distance_to(goal.position) < 1e-3);
    }
}
