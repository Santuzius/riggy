use std::f32::consts::FRAC_PI_2;

use super::flying::{NOTICED, NOTICING_LIMIT, turned_to};
use super::*;

#[test]
fn it_looks_where_the_user_sees_something_however_it_is_turned() {
    for side in [-0.5_f32, 0.0, 0.3] {
        let turned = Basis::from_axis_angle(Vector3::UP, side);
        for (place, direction) in [
            (Vector2::new(0.8, 0.0), 1.0),
            (Vector2::ZERO, 0.0),
            (Vector2::new(-0.8, 0.0), -1.0),
        ] {
            let angles = turned_to(place, turned);
            let seen = side + angles.x;
            assert!((seen - direction * (0.8 / NOTICED).atan()).abs() < 1e-4);
            assert!(angles.y.abs() < 1e-4);
        }
    }
    let away = turned_to(Vector2::ZERO, Basis::from_axis_angle(Vector3::UP, 3.0));
    assert_eq!(away.x.abs(), NOTICING_LIMIT.x);
}

#[test]
fn it_turns_equally_far_in_all_directions() {
    let aside = turned_to(Vector2::new(0.7, 0.0), Basis::IDENTITY).x;
    assert!(aside > 1.0);
    for step in 0..16_u8 {
        let place = Vector2::from_angle(f32::from(step) * FRAC_PI_2 / 4.0) * 0.7;
        let angles = turned_to(place, Basis::IDENTITY);
        let rotation = Vector3::new(angles.y, angles.x, 0.0);
        let ahead = Basis::from_euler(EulerOrder::YXZ, rotation) * Vector3::BACK;
        assert!((ahead.angle_to(Vector3::BACK) - aside).abs() < 1e-3);
        assert!(Vector2::new(ahead.x, ahead.y).angle_to(place).abs() < 1e-3);
    }
}
