//! The text that is being played.

use std::time::Instant;

use riggy_domain::ports::SAMPLE_RATE;

use super::loudness::Measure;

/// Sound that is collected before the first is played, so that a slow server causes no gaps.
const LEAD: f64 = 0.2;

/// The text between the thread that fetches it and the one that plays it.
#[derive(Default)]
pub(super) struct Track {
    pub(super) samples: Vec<f32>,
    /// All samples are there.
    pub(super) complete: bool,
    /// The next sample to play. Fractions appear where the device wants another rate.
    position: f64,
    started: bool,
    /// Measures of `samples`, each with the sample at its middle, and how many of them have been heard.
    pub(super) measures: Vec<(usize, Measure)>,
    told: usize,
    /// When the last sample is heard.
    pub(super) end: Option<Instant>,
}

impl Track {
    /// The next sample for a device that takes `rate` of them per second. Where the server is behind, there is silence.
    pub(super) fn next(&mut self, rate: u32) -> f32 {
        if !self.started {
            self.started =
                self.complete || self.samples.len() as f64 >= LEAD * f64::from(SAMPLE_RATE);
            if !self.started {
                return 0.0;
            }
        }
        let index = self.position as usize;
        let Some(&sample) = self.samples.get(index) else {
            return 0.0;
        };
        let following = self.samples.get(index + 1).copied();
        if following.is_none() && !self.complete {
            return 0.0;
        }
        let part = (self.position - index as f64) as f32;
        self.position += f64::from(SAMPLE_RATE) / f64::from(rate);
        sample + (following.unwrap_or(0.0) - sample) * part
    }

    pub(super) fn over(&self) -> bool {
        self.complete && self.position as usize >= self.samples.len()
    }

    /// The measure whose middle has just been played, once.
    pub(super) fn passed_measure(&mut self) -> Option<Measure> {
        let (middle, measure) = *self.measures.get(self.told)?;
        (middle as f64 <= self.position).then(|| {
            self.told += 1;
            measure
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_waits_for_its_lead_and_ends_after_its_last_sample() {
        let mut track = Track {
            samples: vec![0.5; 100],
            ..Default::default()
        };
        assert_eq!(track.next(SAMPLE_RATE), 0.0);
        assert!(!track.started);
        track.complete = true;
        assert!((0..100).all(|_| track.next(SAMPLE_RATE) == 0.5));
        assert!(track.over());
        assert_eq!(track.next(SAMPLE_RATE), 0.0);
    }

    #[test]
    fn a_device_with_twice_the_rate_gets_samples_in_between() {
        let mut track = Track {
            samples: vec![0.0, 1.0, 0.0],
            complete: true,
            ..Default::default()
        };
        let played: Vec<f32> = (0..6).map(|_| track.next(2 * SAMPLE_RATE)).collect();
        assert_eq!(played, [0.0, 0.5, 1.0, 0.5, 0.0, 0.0]);
    }

    #[test]
    fn a_late_server_makes_a_pause_and_loses_nothing() {
        let mut track = Track {
            samples: vec![0.1, 0.2],
            started: true,
            ..Default::default()
        };
        assert_eq!(
            [track.next(SAMPLE_RATE), track.next(SAMPLE_RATE)],
            [0.1, 0.0]
        );
        track.samples.push(0.3);
        track.complete = true;
        assert_eq!(
            [track.next(SAMPLE_RATE), track.next(SAMPLE_RATE)],
            [0.2, 0.3]
        );
    }

    #[test]
    fn measures_come_when_their_middle_is_played() {
        let quiet = Measure {
            level: 0.0,
            bands: [0.0; 8],
        };
        let mut track = Track {
            samples: vec![0.0; 10],
            complete: true,
            measures: vec![(2, quiet), (4, quiet)],
            ..Default::default()
        };
        let told: Vec<bool> = (0..6)
            .map(|_| {
                track.next(SAMPLE_RATE);
                track.passed_measure().is_some()
            })
            .collect();
        assert_eq!(told, [false, true, false, true, false, false]);
    }
}
