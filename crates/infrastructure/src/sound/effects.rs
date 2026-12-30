//! Makes the voice sound as if it came from somewhere else, piece by piece while it arrives.

use riggy_domain::ports::SAMPLE_RATE;
use riggy_domain::speech::VoiceEffect;

use super::filters::{Biquad, Chain, Chance, Comb, Delay, Press, Smear, Wave};

const RATE: f32 = SAMPLE_RATE as f32;
/// How much louder than the plain voice an effect is, in dB. Measured as equally loud, it was heard as quieter.
const EXTRA: f32 = 4.0;
/// The loudness of a plain voice in dB below full scale, as long as nothing of the present one is known, and for how many seconds of speech that counts.
const USUAL: f32 = -27.0;
const USUAL_FOR: f32 = 0.5;
/// How far the background noise is below the voice at its strongest, in dB.
const STRONGEST_NOISE: f32 = -20.0;
/// Seconds in which the noise comes and goes.
const FADE: f32 = 0.08;
/// Above this the loudest samples are bent instead of cut.
const BEND: f32 = 0.8;

type Change = Box<dyn FnMut(f32) -> f32>;

pub struct Effect {
    change: Change,
    noise: Option<Change>,
    level: Level,
    /// How long the effect goes on after the voice, in samples.
    tail: usize,
    /// Samples given so far.
    given: usize,
}

impl Effect {
    /// None for the plain voice. `noise` goes from 0 (none) to 1.
    pub fn new(effect: VoiceEffect, noise: f32) -> Option<Self> {
        // Also how loud the changed voice is before it gets its final loudness, in dB.
        let (change, loudness, tail) = match effect {
            VoiceEffect::None => return None,
            VoiceEffect::Radio => (valve_radio(9.0), -26.0, FADE),
            VoiceEffect::RadioStrong => (valve_radio(22.0), -31.0, FADE),
            VoiceEffect::Tinny => (tinny(), -26.0, 0.15),
            VoiceEffect::Intercom => (intercom(), -14.0, FADE),
            VoiceEffect::Hologram => (hologram(), -21.0, 0.35),
        };
        let height = decibels(loudness + STRONGEST_NOISE) * noise * noise;
        let noise = match effect {
            _ if noise <= 0.0 => None,
            VoiceEffect::Radio | VoiceEffect::RadioStrong => Some(hiss(height)),
            VoiceEffect::Intercom => Some(grain(height)),
            VoiceEffect::None | VoiceEffect::Tinny | VoiceEffect::Hologram => None,
        };
        Some(Self {
            change,
            noise,
            level: Level::new(loudness),
            tail: (tail * RATE) as usize,
            given: 0,
        })
    }

    pub fn changed(&mut self, samples: &[f32]) -> Vec<f32> {
        samples.iter().map(|&x| self.next(x, 1.0)).collect()
    }

    /// What is still heard after the last sample.
    pub fn rest(&mut self) -> Vec<f32> {
        (0..self.tail)
            .map(|i| self.next(0.0, (self.tail - i) as f32 / (FADE * RATE)))
            .collect()
    }

    /// `presence` below 1 makes the noise quieter.
    fn next(&mut self, x: f32, presence: f32) -> f32 {
        let voice = (self.change)(x);
        let gain = self.level.gain(x, voice);
        let noise = self.noise.as_mut().map_or(0.0, |noise| {
            let begun = self.given as f32 / (FADE * RATE);
            noise(0.0) * begun.min(presence).min(1.0)
        });
        self.given += 1;
        bent((voice + noise) * gain)
    }
}

/// Keeps the changed voice as loud as it should be, whichever voice it is: compares both since the beginning.
struct Level {
    plain: Chain,
    changed: Chain,
    /// The energy of each so far.
    energies: (f32, f32),
}

impl Level {
    fn new(loudness: f32) -> Self {
        let energy = |loudness: f32| decibels(loudness).powi(2) * USUAL_FOR * RATE;
        Self {
            plain: Chain::ear(),
            changed: Chain::ear(),
            energies: (energy(USUAL), energy(loudness)),
        }
    }

    fn gain(&mut self, plain: f32, changed: f32) -> f32 {
        self.energies.0 += self.plain.next(plain).powi(2);
        self.energies.1 += self.changed.next(changed).powi(2);
        decibels(EXTRA) * (self.energies.0 / self.energies.1).sqrt()
    }
}

fn decibels(gain: f32) -> f32 {
    10f32.powf(gain / 20.0)
}

fn bent(x: f32) -> f32 {
    let over = x.abs() - BEND;
    if over <= 0.0 {
        return x;
    }
    let room = 1.0 - BEND;
    (BEND + room * (over / room).tanh()).copysign(x)
}

/// An old valve radio: boxy, warm and pressed, and it breathes a little. `drive` is how much its valves distort.
fn valve_radio(drive: f32) -> Change {
    const LEAN: f32 = 0.45;
    let mut before = Chain::band(380.0, 3000.0, 4);
    let mut press = Press::new(5.0);
    let mut case = Chain::default()
        .then(Biquad::peak(850.0, 5.0, 1.2))
        .then(Biquad::peak(1900.0, 7.0, 1.4));
    let mut behind = Chain::band(380.0, 3000.0, 4);
    let mut body = Comb::new(0.0013, 0.5);
    let (mut flutter, mut swell) = (Wave::new(6.5), Wave::new(0.5));
    Box::new(move |x| {
        let x = case.next(press.next(before.next(x)));
        let x = behind.next(((drive * x + LEAN).tanh() - LEAN.tanh()) / drive);
        let x = x + 0.3 * body.next(x);
        x * (1.0 + 0.10 * flutter.next()) * (1.0 + 0.06 * swell.next())
    })
}

/// A small loudspeaker in a metal body.
fn tinny() -> Change {
    const DRIVE: f32 = 4.0;
    const LEAN: f32 = 0.1;
    let mut before = Chain::band(380.0, 6000.0, 2);
    let mut press = Press::new(2.0);
    let mut metal = (Comb::new(0.0021, 0.62), Comb::new(0.0034, -0.55));
    let mut behind = Chain::band(350.0, 7000.0, 2)
        .then(Biquad::peak(950.0, 6.0, 3.0))
        .then(Biquad::peak(2100.0, 8.0, 4.0))
        .then(Biquad::peak(3650.0, 6.0, 5.0));
    Box::new(move |x| {
        let x = press.next(before.next(x));
        let x = ((DRIVE * x + LEAN).tanh() - LEAN.tanh()) / DRIVE;
        behind.next(0.55 * x + 0.5 * metal.0.next(x) + 0.35 * metal.1.next(x))
    })
}

/// How many samples a digital radio keeps the same value: it sends 8000 a second.
const HOLD: usize = SAMPLE_RATE as usize / 8000;

/// A digital ship's radio: few values a second in coarse steps, pressed, with its low notes.
fn intercom() -> Change {
    const STEPS: f32 = 48.0;
    let mut before = Chain::band(170.0, 3700.0, 4);
    let mut press = Press::new(6.0);
    let mut bright = Chain::default()
        .then(Biquad::peak(2700.0, 7.0, 0.8))
        .then(Biquad::high_shelf(1300.0, 12.0));
    let mut sharp = Chain::below(3700.0, 8);
    let mut hold = Hold::default();
    let mut behind = Chain::below(4600.0, 4);
    Box::new(move |x| {
        let x = bright.next(press.next(before.next(x)));
        let x = 0.7 * (3.2 * x).clamp(-0.6, 0.6) + 0.3 * x;
        let x = sharp.next(x);
        behind.next(hold.next(|| (x * STEPS).round() / STEPS))
    })
}

/// A calm, clear voice with bright edges and a very short, faint room behind it.
fn hologram() -> Change {
    let mut low = Chain::above(130.0, 2);
    let mut press = Press::new(3.0);
    let mut bright = Chain::below(5600.0, 6)
        .then(Biquad::high_shelf(1400.0, 9.0))
        .then(Biquad::peak(4200.0, 5.0, 0.8));
    let mut double = (Delay::new(0.02), Wave::new(0.6));
    let mut smears = [0.0047, 0.0083, 0.0131].map(|seconds| Smear::new(seconds, 0.6));
    let mut walls = [
        (0.0386, 0.60),
        (0.0433, 0.57),
        (0.0525, 0.51),
        (0.0645, 0.44),
    ]
    .map(|(seconds, part)| (Delay::new(seconds), Comb::new(seconds, part)));
    Box::new(move |x| {
        let voice = bright.next(press.next(low.next(x)));
        let late = (0.009 + 0.0012 * double.1.next()) * RATE;
        let double = double.0.before(voice, late);
        let smeared = smears.iter_mut().fold(voice, |x, smear| smear.next(x));
        let room: f32 = walls
            .iter_mut()
            .map(|(way, wall)| wall.next(way.next(smeared)))
            .sum();
        voice + 0.35 * double + 0.55 / 4.0 * room
    })
}

/// The noise of an old radio: even and soft.
fn hiss(height: f32) -> Change {
    /// The height of what the band leaves of the random numbers.
    const LEFT: f32 = 0.27;
    let mut chance = Chance::new();
    let mut band = Chain::band(500.0, 3000.0, 2);
    Box::new(move |_| band.next(chance.next()) * height / LEFT)
}

/// The noise of a digital radio: single small steps that flicker.
fn grain(height: f32) -> Change {
    /// How many of the values are not zero.
    const SHARE: f32 = 1.0 / 12.0;
    let mut chance = Chance::new();
    let mut hold = Hold::default();
    let mut soft = Chain::below(4600.0, 4);
    Box::new(move |_| {
        let step = hold.next(|| {
            let value = chance.next();
            if value.abs() < SHARE {
                value.signum()
            } else {
                0.0
            }
        });
        soft.next(step) * height / SHARE.sqrt()
    })
}

/// Takes a new value only every [`HOLD`] samples.
#[derive(Default)]
struct Hold {
    value: f32,
    count: usize,
}

impl Hold {
    fn next(&mut self, value: impl FnOnce() -> f32) -> f32 {
        if self.count == 0 {
            self.value = value();
        }
        self.count = (self.count + 1) % HOLD;
        self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [VoiceEffect; 5] = [
        VoiceEffect::Radio,
        VoiceEffect::RadioStrong,
        VoiceEffect::Tinny,
        VoiceEffect::Intercom,
        VoiceEffect::Hologram,
    ];

    /// Something like a voice: a low tone with its overtones, in syllables.
    fn voice(height: f32) -> Vec<f32> {
        let mut tones: Vec<_> = (1..20).map(|i| Wave::new(210.0 * i as f32)).collect();
        let mut syllables = Wave::new(2.0);
        (0..72_000)
            .map(|_| {
                let sum: f32 = (tones.iter_mut().zip(1..))
                    .map(|(tone, i)| tone.next() / i as f32)
                    .sum();
                height * sum * syllables.next().max(0.0)
            })
            .collect()
    }

    fn whole(kind: VoiceEffect, noise: f32, sound: &[f32], piece: usize) -> Vec<f32> {
        let mut effect = Effect::new(kind, noise).unwrap();
        let mut whole: Vec<f32> = sound
            .chunks(piece)
            .flat_map(|samples| effect.changed(samples))
            .collect();
        whole.extend(effect.rest());
        whole
    }

    /// Loudness in dB, as the ear hears it.
    fn loudness(sound: &[f32]) -> f32 {
        let mut ear = Chain::ear();
        let energy: f32 = sound.iter().map(|x| ear.next(*x).powi(2)).sum();
        10.0 * (energy / sound.len() as f32).log10()
    }

    #[test]
    fn effects_are_equally_loud_for_quiet_and_loud_voices() {
        for height in [0.05, 0.2] {
            let plain = voice(height);
            for kind in ALL {
                let changed = whole(kind, 0.0, &plain, 4800);
                let more = loudness(&changed[24_000..72_000]) - loudness(&plain[24_000..]);
                assert!(
                    (more - EXTRA).abs() < 2.0,
                    "{kind:?} at {height}: {more} dB"
                );
                assert!(changed.iter().all(|x| x.abs() <= 1.0));
            }
        }
    }

    #[test]
    fn effects_do_not_depend_on_the_pieces_and_fade_away() {
        let plain = voice(0.1);
        for kind in ALL {
            let changed = whole(kind, 1.0, &plain, 777);
            assert_eq!(changed, whole(kind, 1.0, &plain, 5000));
            assert!(changed.len() > plain.len());
            assert!(changed.last().unwrap().abs() < 0.01, "{kind:?}");
        }
    }

    #[test]
    fn only_some_effects_have_noise_and_only_if_it_is_wanted() {
        let silence = [0.0; 24_000];
        for kind in ALL {
            let level = |noise| loudness(&whole(kind, noise, &silence, 4800)[4800..24_000]);
            assert!(level(0.0) < -90.0, "{kind:?}: {}", level(0.0));
            if matches!(kind, VoiceEffect::Tinny | VoiceEffect::Hologram) {
                assert!(level(1.0) < -90.0);
                continue;
            }
            let expected = USUAL + EXTRA + STRONGEST_NOISE;
            assert!(
                (level(1.0) - expected).abs() < 4.0,
                "{kind:?}: {}",
                level(1.0)
            );
            assert!((level(1.0) - level(0.5) - 12.0).abs() < 0.5);
        }
        assert!(Effect::new(VoiceEffect::None, 1.0).is_none());
    }
}
