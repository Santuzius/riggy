//! The iris of Riggy's camera, which behaves like a human pupil: above all it follows the light. It is a bit narrower for something close, and something new widens it for a moment.

use crate::avatar::camera::{Focus, USER};
use crate::motion::eased;

/// How wide the opening is in the dark and in front of a white screen, as a part of the lens; `main_lens.gdshader` draws it.
const WIDTHS: (f32, f32) = (0.52, 0.22);
/// The narrowest and the widest that the blades allow.
const LIMITS: (f32, f32) = (0.16, 0.68);
/// How well it tells weak lights apart: the higher, the more it narrows in weak light already.
const SENSITIVITY: f32 = 20.0;
/// How fast it narrows and widens. Like a pupil it is quicker to protect itself from light than to get used to the dark.
const NARROWS: f32 = 5.0;
const WIDENS: f32 = 1.5;
/// How much wider it gets on the whole way of the focus.
const FAR_WIDENS: f32 = 0.35;
/// How much wider something new makes it, and after how many seconds it is widest.
const SURPRISE: f32 = 0.5;
const SURPRISED: f32 = 0.35;

#[derive(Clone, Copy, Debug, Default)]
pub struct Iris {
    /// How wide it is for the light alone. None before the first light.
    adapted: Option<f32>,
    /// How long ago something new has happened, in seconds, and how strong that was.
    surprise: Option<(f32, f32)>,
}

impl Iris {
    /// Something new happens; `strength` 1 is the usual surprise.
    pub fn surprise(&mut self, strength: f32) {
        self.surprise = Some((0.0, strength));
    }

    /// How wide it is `delta` seconds later in this light; 1 is that of a white screen.
    pub fn after(&mut self, light: f32, focus: Focus, delta: f32) -> f32 {
        let goal = adapted_to(light);
        let before = self.adapted.unwrap_or(goal);
        let rate = if goal < before { NARROWS } else { WIDENS };
        let adapted = eased(before, goal, rate, delta);
        // Comes to rest at some time, so that nothing has to be set any more.
        let adapted = if (adapted - goal).abs() < 1e-3 {
            goal
        } else {
            adapted
        };
        self.adapted = Some(adapted);
        let mut wider = 1.0 + FAR_WIDENS * (focus.place - Focus::on(USER));
        if let Some((age, strength)) = &mut self.surprise {
            *age += delta;
            let part = *age / SURPRISED;
            wider += SURPRISE * *strength * part * (1.0 - part).exp();
            if part > 12.0 {
                self.surprise = None;
            }
        }
        (adapted * wider).clamp(LIMITS.0, LIMITS.1)
    }
}

/// How wide it is in this light. As for an eye, twice the light is about the same step everywhere.
fn adapted_to(light: f32) -> f32 {
    let (dark, bright) = WIDTHS;
    let seen = (SENSITIVITY * light.max(0.0)).ln_1p() / SENSITIVITY.ln_1p();
    dark + (bright - dark) * seen.min(1.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::avatar::camera::{FAR, PICTURE};

    fn focused(metres: f32) -> Focus {
        (0..300).fold(Focus::default(), |focus, _| {
            focus.towards(metres, 1.0 / 30.0)
        })
    }

    /// How wide it is after this many seconds.
    fn width(iris: &mut Iris, light: f32, seconds: f32) -> f32 {
        let pictures = (seconds * 30.0) as u32;
        (0..pictures).fold(0.0, |_, _| iris.after(light, Focus::default(), 1.0 / 30.0))
    }

    #[test]
    fn light_counts_most() {
        let at = |light, metres| Iris::default().after(light, focused(metres), 0.0);
        assert!(at(0.0, USER) > at(0.05, USER) && at(0.05, USER) > at(1.0, USER));
        assert!(at(0.05, PICTURE) < at(0.05, USER) && at(0.05, USER) < at(0.05, FAR));
        assert!(at(0.0, PICTURE) > 1.5 * at(1.0, FAR));
    }

    #[test]
    fn it_narrows_faster_than_it_widens() {
        let mut iris = Iris::default();
        let dark = width(&mut iris, 0.0, 1.0);
        let narrowed = dark - width(&mut iris, 1.0, 0.3);
        let bright = width(&mut iris, 1.0, 5.0);
        let widened = width(&mut iris, 0.0, 0.3) - bright;
        assert!(narrowed > 1.8 * widened && widened > 0.0);
    }

    #[test]
    fn a_surprise_passes() {
        let mut iris = Iris::default();
        let usual = width(&mut iris, 0.1, 1.0);
        iris.surprise(1.0);
        assert!(width(&mut iris, 0.1, SURPRISED) > 1.3 * usual);
        assert_eq!(width(&mut iris, 0.1, 5.0), usual);
    }

    #[test]
    fn the_blades_always_leave_an_opening() {
        for light in [0.0, 1.0, 50.0] {
            for metres in [PICTURE, FAR] {
                let mut iris = Iris::default();
                iris.surprise(1.5);
                for _ in 0..60 {
                    let width = iris.after(light, focused(metres), 1.0 / 30.0);
                    assert!((LIMITS.0..=LIMITS.1).contains(&width));
                }
            }
        }
    }
}
