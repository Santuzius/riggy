//! Movements that are calculated because they depend on what happens; everything else is an animation in the Godot files.

/// The way from `value` to `goal` after `delta` seconds, fast at first and then ever slower. About two thirds of it take `1 / rate` seconds, however many pictures are drawn meanwhile.
pub fn eased(value: f32, goal: f32, rate: f32, delta: f32) -> f32 {
    goal + (value - goal) * (-rate * delta).exp()
}

/// Splits a direction of looking between the face, which turns first and only so far, and the body, which follows.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Turn {
    pub body: f32,
    pub face: f32,
}

impl Turn {
    const BODY_RATE: f32 = 2.0;
    const FACE_RATE: f32 = 12.0;

    pub fn towards(self, goal: f32, face_limit: f32, delta: f32) -> Self {
        let body = eased(self.body, goal, Self::BODY_RATE, delta);
        let rest = (goal - body).clamp(-face_limit, face_limit);
        Self {
            body,
            face: eased(self.face, rest, Self::FACE_RATE, delta),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movements_do_not_depend_on_the_frame_rate() {
        let after_a_second = |frames: u8| {
            (0..frames).fold(0.0, |value, _| {
                eased(value, 1.0, 3.0, 1.0 / f32::from(frames))
            })
        };
        assert!((after_a_second(10) - after_a_second(60)).abs() < 1e-3);
    }

    #[test]
    fn the_face_turns_first_and_the_body_takes_over() {
        let mut turn = Turn::default();
        for _ in 0..6 {
            turn = turn.towards(0.4, 0.15, 1.0 / 30.0);
        }
        assert!(turn.face > 0.1 && turn.face <= 0.15);
        for _ in 0..150 {
            turn = turn.towards(0.4, 0.15, 1.0 / 30.0);
        }
        assert!((turn.body - 0.4).abs() < 0.01 && turn.face.abs() < 0.01);
    }
}
