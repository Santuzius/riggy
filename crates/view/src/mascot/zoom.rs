//! How Riggy changes its size without a flicker.
//!
//! Desktops do not apply a window's new size and its new picture at the same moment, so for some pictures Riggy would be gone or in the wrong place. A second window therefore takes over while the size changes: it is as large as Riggy can get and shows it at exactly the same place. Each window is changed only while the other one shows Riggy.

/// For how many pictures a window has had its size before the other one may rely on it.
const READY: u8 = 6;
/// The same for a window that has stopped to show Riggy.
const GONE: u8 = READY + 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// Only the usual window is used.
    #[default]
    Resting,
    /// The large window has been told its place and shows Riggy as well.
    Opening,
    /// Only the large window shows Riggy, in any size.
    Open,
    /// The usual window gets its new size.
    Closing,
    /// Both show Riggy again, then only the usual one.
    Leaving,
}

/// Which window does what at the moment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Zoom {
    phase: Phase,
    pictures: u8,
}

/// What has to be done now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The large window gets its place.
    PlaceLarge,
    /// The usual window gets its place and its new size.
    PlaceUsual,
    /// The large window becomes small again.
    ParkLarge,
}

impl Zoom {
    /// The user wants another size.
    pub fn begin(&mut self) -> Option<Step> {
        match self.phase {
            Phase::Opening | Phase::Open => None,
            // The usual window is not seen yet.
            Phase::Closing => {
                self.enter(Phase::Open);
                None
            }
            Phase::Resting | Phase::Leaving => {
                self.enter(Phase::Opening);
                Some(Step::PlaceLarge)
            }
        }
    }

    /// Goes on by one picture. `sized` tells whether the window that has got a new size last already has it, `settled` whether Riggy has reached the size the user wants.
    pub fn next(&mut self, sized: bool, settled: bool) -> Option<Step> {
        self.pictures = if sized { self.pictures + 1 } else { 0 };
        let ready = self.pictures >= READY;
        match self.phase {
            Phase::Opening if ready => self.enter(Phase::Open),
            Phase::Open if settled => {
                self.enter(Phase::Closing);
                return Some(Step::PlaceUsual);
            }
            Phase::Closing if ready => self.enter(Phase::Leaving),
            // The large window has shown nothing for a while.
            Phase::Leaving if self.pictures >= GONE => {
                self.enter(Phase::Resting);
                return Some(Step::ParkLarge);
            }
            _ => {}
        }
        // There is no need to count any further.
        self.pictures = self.pictures.min(GONE);
        None
    }

    fn enter(&mut self, phase: Phase) {
        *self = Self { phase, pictures: 0 };
    }

    pub fn rests(self) -> bool {
        self.phase == Phase::Resting
    }

    /// The size may change, since the large window alone shows Riggy.
    pub fn is_free(self) -> bool {
        self.phase == Phase::Open
    }

    /// The large window is the one that gets a new size.
    pub fn waits_for_large(self) -> bool {
        self.phase == Phase::Opening
    }

    pub fn usual_shows(self) -> bool {
        matches!(self.phase, Phase::Resting | Phase::Opening | Phase::Leaving)
    }

    pub fn large_shows(self) -> bool {
        match self.phase {
            Phase::Opening | Phase::Open | Phase::Closing => true,
            Phase::Leaving => self.pictures < READY,
            Phase::Resting => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_window_shows_riggy_at_any_time() {
        let mut zoom = Zoom::default();
        let mut steps = Vec::new();
        for picture in 0..200_u8 {
            // The user turns the wheel at the beginning and again while the usual window comes back.
            if picture < 10 || picture == 45 {
                steps.extend(zoom.begin());
            }
            let sized = picture % 40 > 3;
            let settled = picture > 35 && picture.abs_diff(47) > 4;
            let before = zoom;
            let step = zoom.next(sized, settled);
            assert!(zoom.usual_shows() || zoom.large_shows());
            // What shows Riggy alone stays as it is.
            match step {
                Some(Step::PlaceUsual) => assert!(!before.usual_shows()),
                Some(Step::ParkLarge) => assert!(!before.large_shows()),
                _ => {}
            }
            steps.extend(step);
        }
        assert!(zoom.rests());
        assert_eq!(steps.first(), Some(&Step::PlaceLarge));
        assert_eq!(steps.last(), Some(&Step::ParkLarge));
    }
}
