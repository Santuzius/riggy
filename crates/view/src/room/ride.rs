//! How the camera of a room rides to a monitor and back and how it zooms in. Without Godot's nodes, so that tests can look at it.

use godot::prelude::*;

use crate::motion::Glide;

/// How fast the camera rides: most of the way takes `4 / RIDE_RATE` seconds.
const RIDE_RATE: f32 = 4.2;

/// How much larger than a monitor the view in front of it is.
pub const RIM: f32 = 1.06;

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

#[cfg(test)]
mod tests {
    use super::super::surface::tests::on_the_right;
    use super::*;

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
