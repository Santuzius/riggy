//! How loud the voice is and in which pitches, for everything of Riggy that moves with it.

use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};
use riggy_domain::ports::SAMPLE_RATE;
use riggy_domain::speech::BANDS;

/// Samples of one measure (43 ms) and from one to the next (20 ms).
const WINDOW: usize = 1024;
const STEP: usize = 480;
const LOWEST: f32 = 100.0;
const HIGHEST: f32 = 8000.0;
/// The levels in dB below full scale that count as silent and as loud, for the whole sound and for one band.
const WHOLE: (f32, f32) = (-48.0, -14.0);
const BAND: (f32, f32) = (-60.0, -22.0);

/// Level and bands from 0 (silent) to 1 (loud).
#[derive(Clone, Copy, Debug)]
pub struct Measure {
    pub level: f32,
    pub bands: [f32; BANDS],
}

pub struct Meter {
    transform: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    /// The samples not measured completely yet, and the place of the first of them.
    samples: Vec<f32>,
    first: usize,
}

impl Meter {
    pub fn new() -> Self {
        let turn = std::f32::consts::TAU / WINDOW as f32;
        Self {
            transform: RealFftPlanner::new().plan_fft_forward(WINDOW),
            window: (0..WINDOW)
                .map(|i| 0.5 - 0.5 * (turn * i as f32).cos())
                .collect(),
            samples: Vec::new(),
            first: 0,
        }
    }

    /// The measures that `samples` complete, each with the place of the sample at its middle.
    pub fn measures(&mut self, samples: &[f32]) -> Vec<(usize, Measure)> {
        self.samples.extend_from_slice(samples);
        let mut measures = Vec::new();
        while self.samples.len() >= WINDOW {
            measures.push((self.first + WINDOW / 2, self.measure()));
            self.samples.drain(..STEP);
            self.first += STEP;
        }
        measures
    }

    fn measure(&self) -> Measure {
        let samples = &self.samples[..WINDOW];
        let level = samples.iter().map(|x| x * x).sum::<f32>() / WINDOW as f32;
        let mut windowed: Vec<f32> = samples
            .iter()
            .zip(&self.window)
            .map(|(x, w)| x * w)
            .collect();
        let mut spectrum = self.transform.make_output_vec();
        let mut bands = [0.0; BANDS];
        if self.transform.process(&mut windowed, &mut spectrum).is_ok() {
            let spacing = SAMPLE_RATE as f32 / WINDOW as f32;
            for (i, value) in spectrum.iter().enumerate() {
                let place =
                    (i as f32 * spacing / LOWEST).ln() / (HIGHEST / LOWEST).ln() * BANDS as f32;
                if (0.0..BANDS as f32).contains(&place) {
                    // The mean square of this part of the sound; 3/8 is the mean square of the window.
                    bands[place as usize] +=
                        2.0 * value.norm_sqr() / (WINDOW as f32).powi(2) / 0.375;
                }
            }
        }
        Measure {
            level: scaled(level, WHOLE),
            bands: bands.map(|band| scaled(band, BAND)),
        }
    }
}

/// A mean square on the scale from `silent` (0) to `loud` (1) in dB, as the ear hears loudness.
fn scaled(mean_square: f32, (silent, loud): (f32, f32)) -> f32 {
    let level = 10.0 * mean_square.max(1e-12).log10();
    ((level - silent) / (loud - silent)).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(pitch: f32, height: f32) -> Vec<f32> {
        let turn = std::f32::consts::TAU * pitch / SAMPLE_RATE as f32;
        (0..WINDOW)
            .map(|i| height * (turn * i as f32).sin())
            .collect()
    }

    #[test]
    fn a_tone_shows_in_its_band() {
        for (pitch, band) in [(130.0, 0), (700.0, 3), (3500.0, 6), (6000.0, 7)] {
            let (middle, measure) = Meter::new().measures(&tone(pitch, 0.1))[0];
            assert_eq!(middle, WINDOW / 2);
            let loudest = (0..BANDS).max_by(|a, b| measure.bands[*a].total_cmp(&measure.bands[*b]));
            assert_eq!(loudest, Some(band), "{pitch} Hz: {:?}", measure.bands);
        }
    }

    #[test]
    fn silence_is_zero_and_louder_is_more() {
        let level = |height| Meter::new().measures(&tone(500.0, height))[0].1.level;
        assert_eq!(level(0.0), 0.0);
        assert!(level(0.02) < level(0.1) && level(0.1) < level(0.3));
        assert_eq!(level(1.0), 1.0);
    }

    #[test]
    fn measures_do_not_depend_on_the_pieces() {
        let sound: Vec<f32> = (0..5000).map(|i| (i as f32 * 0.1).sin() * 0.2).collect();
        let whole = Meter::new().measures(&sound);
        let mut meter = Meter::new();
        let pieces: Vec<_> = sound
            .chunks(333)
            .flat_map(|piece| meter.measures(piece))
            .collect();
        assert_eq!(whole.len(), (5000 - WINDOW) / STEP + 1);
        assert_eq!(
            whole.iter().map(|m| m.0).collect::<Vec<_>>(),
            pieces.iter().map(|m| m.0).collect::<Vec<_>>()
        );
    }
}
