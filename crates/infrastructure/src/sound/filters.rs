//! The parts the effects are made of. Each takes the sound sample by sample.

use std::f32::consts::TAU;

use riggy_domain::ports::SAMPLE_RATE;

const RATE: f32 = SAMPLE_RATE as f32;

/// A filter with two poles and two zeros.
pub struct Biquad {
    ahead: [f32; 3],
    back: [f32; 2],
    kept: [f32; 2],
}

impl Biquad {
    fn new(b: [f32; 3], a: [f32; 3]) -> Self {
        Self {
            ahead: b.map(|b| b / a[0]),
            back: [a[1] / a[0], a[2] / a[0]],
            kept: [0.0; 2],
        }
    }

    // The formulas of the next four are those of the Audio EQ Cookbook by Robert Bristow-Johnson.

    fn low_pass(pitch: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * pitch / RATE).sin_cos();
        let alpha = sin / (2.0 * q);
        let b = (1.0 - cos) / 2.0;
        Self::new([b, 2.0 * b, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    fn high_pass(pitch: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * pitch / RATE).sin_cos();
        let alpha = sin / (2.0 * q);
        let b = (1.0 + cos) / 2.0;
        Self::new([b, -2.0 * b, b], [1.0 + alpha, -2.0 * cos, 1.0 - alpha])
    }

    /// Raises the pitches around one by `gain` dB. A higher `q` takes fewer of them.
    pub fn peak(pitch: f32, gain: f32, q: f32) -> Self {
        let (sin, cos) = (TAU * pitch / RATE).sin_cos();
        let a = 10f32.powf(gain / 40.0);
        let alpha = sin / (2.0 * q);
        Self::new(
            [1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a],
            [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a],
        )
    }

    /// Raises everything above a pitch by `gain` dB.
    pub fn high_shelf(pitch: f32, gain: f32) -> Self {
        let (sin, cos) = (TAU * pitch / RATE).sin_cos();
        let a = 10f32.powf(gain / 40.0);
        let (more, less) = (a + 1.0, a - 1.0);
        let slope = (2.0 * a).sqrt() * sin;
        Self::new(
            [
                a * (more + less * cos + slope),
                -2.0 * a * (less + more * cos),
                a * (more + less * cos - slope),
            ],
            [
                more - less * cos + slope,
                2.0 * (less - more * cos),
                more - less * cos - slope,
            ],
        )
    }

    pub fn next(&mut self, x: f32) -> f32 {
        let y = self.ahead[0] * x + self.kept[0];
        self.kept[0] = self.ahead[1] * x - self.back[0] * y + self.kept[1];
        self.kept[1] = self.ahead[2] * x - self.back[1] * y;
        y
    }
}

/// Filters one after the other.
#[derive(Default)]
pub struct Chain(Vec<Biquad>);

impl Chain {
    pub fn next(&mut self, x: f32) -> f32 {
        self.0.iter_mut().fold(x, |x, filter| filter.next(x))
    }

    pub fn then(mut self, filter: Biquad) -> Self {
        self.0.push(filter);
        self
    }

    /// Only what lies between two pitches; a higher even `order` cuts more sharply.
    pub fn band(low: f32, high: f32, order: u32) -> Self {
        let mut chain = Self::above(low, order);
        chain.0.extend(Self::below(high, order).0);
        chain
    }

    pub fn above(pitch: f32, order: u32) -> Self {
        Self(
            sharpness(order)
                .map(|q| Biquad::high_pass(pitch, q))
                .collect(),
        )
    }

    pub fn below(pitch: f32, order: u32) -> Self {
        Self(
            sharpness(order)
                .map(|q| Biquad::low_pass(pitch, q))
                .collect(),
        )
    }

    /// What the ear makes of the pitches: highs 4 dB up, lows away. Close to the K weighting of ITU-R BS.1770.
    pub fn ear() -> Self {
        Self(vec![
            Biquad::high_shelf(1500.0, 4.0),
            Biquad::high_pass(38.0, 0.5),
        ])
    }
}

/// The `q` of each part of a Butterworth filter.
fn sharpness(order: u32) -> impl Iterator<Item = f32> {
    (0..order / 2).map(move |part| {
        let angle = TAU / 4.0 * (2 * part + 1) as f32 / order as f32;
        0.5 / angle.cos()
    })
}

/// The last samples.
pub struct Delay {
    samples: Vec<f32>,
    /// Where the next one goes.
    at: usize,
}

impl Delay {
    pub fn new(seconds: f32) -> Self {
        Self {
            samples: vec![0.0; (seconds * RATE).round().max(1.0) as usize],
            at: 0,
        }
    }

    /// The sample from `seconds` of [`Self::new`] ago, whose place `x` takes.
    pub fn next(&mut self, x: f32) -> f32 {
        let old = std::mem::replace(&mut self.samples[self.at], x);
        self.at = (self.at + 1) % self.samples.len();
        old
    }

    /// The oldest sample kept.
    fn oldest(&self) -> f32 {
        self.samples[self.at]
    }

    /// Takes `x` and gives what came `samples` before it, fractions included. The delay has to be longer than that.
    pub fn before(&mut self, x: f32, samples: f32) -> f32 {
        self.next(x);
        let length = self.samples.len();
        let whole = samples as usize;
        let part = samples - whole as f32;
        let at = |back: usize| self.samples[(self.at + 2 * length - 1 - back) % length];
        at(whole) + (at(whole + 1) - at(whole)) * part
    }
}

/// A sound that comes back again and again, `part` of it each time: a body or a room that rings.
pub struct Comb {
    delay: Delay,
    part: f32,
}

impl Comb {
    pub fn new(seconds: f32, part: f32) -> Self {
        Self {
            delay: Delay::new(seconds),
            part,
        }
    }

    pub fn next(&mut self, x: f32) -> f32 {
        let y = (1.0 - self.part.abs()) * x + self.part * self.delay.oldest();
        self.delay.next(y);
        y
    }
}

/// Smears a sound without changing how loud its pitches are.
pub struct Smear {
    delay: Delay,
    part: f32,
}

impl Smear {
    pub fn new(seconds: f32, part: f32) -> Self {
        Self {
            delay: Delay::new(seconds),
            part,
        }
    }

    pub fn next(&mut self, x: f32) -> f32 {
        let old = self.delay.oldest();
        let kept = x + self.part * old;
        self.delay.next(kept);
        old - self.part * kept
    }
}

/// Makes quiet parts louder and loud ones quieter.
pub struct Press {
    /// 1 leaves the sound as it is; the higher, the more even.
    ratio: f32,
    envelope: f32,
}

impl Press {
    /// The size of a sample that stays as it is.
    const MIDDLE: f32 = 0.12;
    /// How fast it follows a sound that gets louder and quieter, in seconds.
    const TIMES: (f32, f32) = (0.004, 0.12);

    pub fn new(ratio: f32) -> Self {
        Self {
            ratio,
            envelope: 0.0,
        }
    }

    pub fn next(&mut self, x: f32) -> f32 {
        let size = x.abs();
        let time = if size > self.envelope {
            Self::TIMES.0
        } else {
            Self::TIMES.1
        };
        let part = (-1.0 / (time * RATE)).exp();
        self.envelope = part * self.envelope + (1.0 - part) * size;
        x * (self.envelope.max(0.01) / Self::MIDDLE).powf(1.0 / self.ratio - 1.0)
    }
}

/// A slow wave between -1 and 1.
pub struct Wave {
    turn: f32,
    step: f32,
}

impl Wave {
    pub fn new(pitch: f32) -> Self {
        Self {
            turn: 0.0,
            step: pitch / RATE,
        }
    }

    pub fn next(&mut self) -> f32 {
        let height = (TAU * self.turn).sin();
        self.turn = (self.turn + self.step).fract();
        height
    }
}

/// Random numbers, the same ones every time (xorshift by George Marsaglia).
pub struct Chance(u32);

impl Chance {
    pub fn new() -> Self {
        Self(0x9E37_79B9)
    }

    /// Between -1 and 1.
    pub fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        self.0 as f32 / u32::MAX as f32 * 2.0 - 1.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How much louder (dB) a tone is behind the filter.
    fn gain(filter: &mut Chain, pitch: f32) -> f32 {
        let mut wave = Wave::new(pitch);
        let (mut before, mut behind) = (0.0, 0.0);
        for i in 0..24_000 {
            let x = wave.next();
            let y = filter.next(x);
            if i > 4000 {
                before += x * x;
                behind += y * y;
            }
        }
        10.0 * (behind / before).log10()
    }

    #[test]
    fn a_band_keeps_its_middle_and_halves_the_power_at_its_edges() {
        for (pitch, expected) in [(400.0, -3.0), (1000.0, 0.0), (3000.0, -3.0)] {
            let found = gain(&mut Chain::band(400.0, 3000.0, 4), pitch);
            assert!((found - expected).abs() < 0.3, "{pitch} Hz: {found} dB");
        }
        assert!(gain(&mut Chain::band(400.0, 3000.0, 4), 100.0) < -40.0);
    }

    #[test]
    fn peaks_and_shelves_raise_by_their_gain() {
        let raised = |filter, pitch| gain(&mut Chain(vec![filter]), pitch);
        assert!((raised(Biquad::peak(1000.0, 6.0, 1.0), 1000.0) - 6.0).abs() < 0.1);
        assert!((raised(Biquad::high_shelf(1000.0, 9.0), 8000.0) - 9.0).abs() < 0.3);
        assert!(raised(Biquad::high_shelf(1000.0, 9.0), 60.0).abs() < 0.3);
    }

    #[test]
    fn a_delay_gives_what_came_before() {
        let mut delay = Delay::new(10.0 / RATE);
        let late: Vec<f32> = (0..20).map(|i| delay.before(i as f32, 2.5)).collect();
        assert_eq!(late[10..13], [7.5, 8.5, 9.5]);
    }
}
