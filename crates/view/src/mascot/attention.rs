//! What catches Riggy's eye on the desktop: the mouse pointer, while it moves near it.

use godot::builtin::Vector2;

/// From which part of the distance on the pointer catches the whole eye. Further out it does so ever less, so that Riggy does not start when the pointer appears.
const WHOLLY: f32 = 0.5;
/// How long a resting pointer stays interesting, in seconds.
const INTERESTING: f32 = 4.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Attention {
    /// Where the pointer was last, and for how many seconds.
    seen: Option<((i32, i32), f32)>,
}

impl Attention {
    /// What Riggy looks at `delta` seconds later while the pointer is at `place`, if that is less than `near` away from its middle: how far it is to the right and up, in the sizes of Riggy. The less the pointer catches its eye, the closer to the middle that is.
    pub fn after(
        &mut self,
        place: Option<(i32, i32)>,
        middle: Vector2,
        size: f32,
        near: f32,
        delta: f32,
    ) -> Option<Vector2> {
        let rests = match (self.seen, place) {
            (Some((before, rests)), Some(now)) if before == now => rests + delta,
            _ => 0.0,
        };
        let (x, y) = place?;
        self.seen = Some(((x, y), rests));
        let away = (Vector2::new(x as f32, y as f32) - middle) / size.max(1.0);
        let is_interesting = away.length() < near && rests < INTERESTING;
        let part = ((near - away.length()) / (near * (1.0 - WHOLLY))).clamp(0.0, 1.0);
        let caught = part * part * (3.0 - 2.0 * part);
        is_interesting.then_some(Vector2::new(away.x, -away.y) * caught)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MIDDLE: Vector2 = Vector2::new(1000.0, 500.0);

    #[test]
    fn only_a_near_pointer_counts() {
        let look = |place| Attention::default().after(place, MIDDLE, 400.0, 1.0, 0.1);
        assert_eq!(look(Some((1100, 600))), Some(Vector2::new(0.25, -0.25)));
        assert_eq!(look(Some((1500, 500))), None);
        assert_eq!(look(None), None);
    }

    #[test]
    fn a_pointer_that_appears_hardly_counts_at_first() {
        let look = |x| {
            let place = Attention::default().after(Some((x, 500)), MIDDLE, 400.0, 1.0, 0.1);
            place.map_or(0.0, |place| place.x)
        };
        assert!(look(1399) > 0.0 && look(1399) < 0.01);
        assert!(look(1350) < look(1300) && look(1300) < look(1250));
    }

    #[test]
    fn a_resting_pointer_gets_boring_until_it_moves() {
        let mut attention = Attention::default();
        let mut look = |x| attention.after(Some((x, 500)), MIDDLE, 400.0, 1.0, 1.0);
        let looked = (0..10).filter(|_| look(900).is_some()).count();
        assert_eq!(looked, 4);
        assert!(look(901).is_some());
    }

    #[test]
    fn a_boring_pointer_stays_boring_after_nobody_told_where_it_is() {
        let mut attention = Attention::default();
        let mut look = |place| attention.after(place, MIDDLE, 400.0, 1.0, 5.0);
        assert!(look(Some((900, 500))).is_some());
        assert!(look(Some((900, 500))).is_none());
        assert!(look(None).is_none());
        assert!(look(Some((900, 500))).is_none());
    }
}
