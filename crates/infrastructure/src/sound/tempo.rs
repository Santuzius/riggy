//! Faster or slower speech in the same pitch, piece by piece while it arrives.

use riggy_domain::ports::SAMPLE_RATE;
use signalsmith_stretch::Stretch;

pub struct Tempo {
    /// None at the tempo of the server.
    stretch: Option<Stretch>,
    factor: f64,
    /// Samples that came in and that went out, without those of the start-up.
    taken: usize,
    given: usize,
    /// What the stretching puts before the first sample, still to be left out.
    head: usize,
    /// The part of a sample that did not fit into the last piece.
    owed: f64,
}

impl Tempo {
    pub fn new(factor: f32) -> Self {
        let factor = f64::from(factor.clamp(0.5, 3.0));
        let stretch = (factor != 1.0).then(|| Stretch::preset_default(1, SAMPLE_RATE));
        let head = stretch.as_ref().map_or(0.0, |stretch| {
            stretch.input_latency() as f64 / factor + stretch.output_latency() as f64
        });
        Self {
            stretch,
            factor,
            taken: 0,
            given: 0,
            head: head as usize,
            owed: 0.0,
        }
    }

    /// `samples` in the new tempo. What is still missing comes with the next piece or with [`Self::rest`].
    pub fn changed(&mut self, samples: &[f32]) -> Vec<f32> {
        self.taken += samples.len();
        let changed = self.stretched(samples);
        self.given += changed.len();
        changed
    }

    /// What is missing at the end.
    pub fn rest(&mut self) -> Vec<f32> {
        let whole = (self.taken as f64 / self.factor).round() as usize;
        let mut rest = Vec::new();
        // Silence pushes the last sounds through.
        while self.stretch.is_some() && self.given + rest.len() < whole {
            rest.extend(self.stretched(&[0.0; 2400]));
        }
        rest.truncate(whole.saturating_sub(self.given));
        self.given += rest.len();
        rest
    }

    fn stretched(&mut self, samples: &[f32]) -> Vec<f32> {
        let Some(stretch) = &mut self.stretch else {
            return samples.to_vec();
        };
        self.owed += samples.len() as f64 / self.factor;
        let length = self.owed as usize;
        self.owed -= length as f64;
        let mut piece = vec![0.0; length];
        stretch.process(samples, &mut piece);
        let head = self.head.min(piece.len());
        self.head -= head;
        piece.split_off(head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_length_follows_the_tempo_in_whatever_pieces_it_comes() {
        for (factor, piece) in [(1.0, 777), (1.25, 2400), (2.0, 1001), (0.75, 4000)] {
            let mut tempo = Tempo::new(factor);
            let tone: Vec<f32> = (0..48_000).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
            let mut changed: Vec<f32> = tone
                .chunks(piece)
                .flat_map(|samples| tempo.changed(samples))
                .collect();
            changed.extend(tempo.rest());
            let expected = (48_000.0 / factor).round() as usize;
            assert_eq!(changed.len(), expected, "tempo {factor}");
            // The tone keeps its loudness from the start to the end.
            for part in [
                &changed[2000..6000],
                &changed[expected - 6000..expected - 2000],
            ] {
                let level = (part.iter().map(|x| x * x).sum::<f32>() / 4000.0).sqrt();
                assert!((level - 0.354).abs() < 0.05, "tempo {factor}: {level}");
            }
        }
    }
}
