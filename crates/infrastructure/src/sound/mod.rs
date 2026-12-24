//! The loudspeakers. Every text gets a stream of its own, so nothing runs while Riggy is silent.

mod loudness;
mod tempo;

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig};
use riggy_domain::ports::{Playback, SAMPLE_RATE, SoundOutput};
use riggy_domain::speech::Loudness;

use loudness::{Measure, Meter};
use tempo::Tempo;

/// Sound that is collected before the first is played, so that a slow server causes no gaps.
const LEAD: f64 = 0.2;

pub struct Loudspeakers;

impl SoundOutput for Loudspeakers {
    fn playback(&self, tempo: f32, heard: Sender<Loudness>) -> Result<Box<dyn Playback>, String> {
        let track = Arc::new(Mutex::new(Track::default()));
        let stream =
            stream(track.clone(), heard).map_err(|err| format!("no sound output: {err}"))?;
        Ok(Box::new(Played {
            track,
            tempo: Tempo::new(tempo),
            meter: Meter::new(),
            _stream: stream,
        }))
    }
}

/// The text between the thread that fetches it and the one that plays it.
#[derive(Default)]
struct Track {
    samples: Vec<f32>,
    /// All samples are there.
    complete: bool,
    /// The next sample to play. Fractions appear where the device wants another rate.
    position: f64,
    started: bool,
    /// Measures of `samples`, each with the sample at its middle, and how many of them have been heard.
    measures: Vec<(usize, Measure)>,
    told: usize,
    /// When the last sample is heard.
    end: Option<Instant>,
}

impl Track {
    /// The next sample for a device that takes `rate` of them per second. Where the server is behind, there is silence.
    fn next(&mut self, rate: u32) -> f32 {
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

    fn over(&self) -> bool {
        self.complete && self.position as usize >= self.samples.len()
    }

    /// The measure whose middle has just been played, once.
    fn passed_measure(&mut self) -> Option<Measure> {
        let (middle, measure) = *self.measures.get(self.told)?;
        (middle as f64 <= self.position).then(|| {
            self.told += 1;
            measure
        })
    }
}

struct Played {
    track: Arc<Mutex<Track>>,
    tempo: Tempo,
    meter: Meter,
    _stream: cpal::Stream,
}

impl Played {
    fn add(&mut self, samples: &[f32], complete: bool) {
        let measures = self.meter.measures(samples);
        let mut track = self.track.lock().unwrap();
        track.samples.extend_from_slice(samples);
        track.measures.extend(measures);
        track.complete = complete;
    }
}

impl Playback for Played {
    fn push(&mut self, samples: &[f32]) {
        let samples = self.tempo.changed(samples);
        self.add(&samples, false);
    }

    fn finish(&mut self) {
        let rest = self.tempo.rest();
        self.add(&rest, true);
    }

    fn played(&self) -> bool {
        self.track
            .lock()
            .unwrap()
            .end
            .is_some_and(|end| Instant::now() >= end)
    }
}

fn stream(track: Arc<Mutex<Track>>, heard: Sender<Loudness>) -> Result<cpal::Stream, String> {
    let device = cpal::default_host()
        .default_output_device()
        .ok_or("there is no loudspeaker")?;
    let usual = device
        .default_output_config()
        .map_err(|err| err.to_string())?;
    // The sound server converts the rate better than this module; only a bare device does not offer it.
    let own_rate = device
        .supported_output_configs()
        .ok()
        .and_then(|mut configs| {
            configs.find(|config| {
                config.channels() == usual.channels()
                    && config.sample_format() == usual.sample_format()
                    && (config.min_sample_rate()..=config.max_sample_rate()).contains(&SAMPLE_RATE)
            })
        });
    let config = own_rate.map_or(usual, |config| config.with_sample_rate(SAMPLE_RATE));
    let format = config.sample_format();
    let config: StreamConfig = config.into();
    let stream = match format {
        SampleFormat::F32 => typed_stream::<f32>(&device, config, track, heard),
        SampleFormat::I16 => typed_stream::<i16>(&device, config, track, heard),
        SampleFormat::I32 => typed_stream::<i32>(&device, config, track, heard),
        other => return Err(format!("the loudspeakers want {other:?} samples")),
    };
    let stream = stream.map_err(|err| err.to_string())?;
    stream.play().map_err(|err| err.to_string())?;
    Ok(stream)
}

fn typed_stream<T: SizedSample + FromSample<f32>>(
    device: &cpal::Device,
    config: StreamConfig,
    track: Arc<Mutex<Track>>,
    heard: Sender<Loudness>,
) -> Result<cpal::Stream, cpal::Error> {
    let rate = config.sample_rate;
    let channels = usize::from(config.channels);
    let fill = move |data: &mut [T], info: &OutputCallbackInfo| {
        let time = info.timestamp();
        let delay = time.playback.saturating_duration_since(time.callback);
        let after = |frame: usize| delay + Duration::from_secs_f64(frame as f64 / f64::from(rate));
        let mut track = track.lock().unwrap();
        for (i, frame) in data.chunks_mut(channels).enumerate() {
            frame.fill(T::from_sample(track.next(rate)));
            if let Some(Measure { level, bands }) = track.passed_measure() {
                let at = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    + after(i);
                let _ = heard.send(Loudness {
                    at: at.as_millis() as u64,
                    level,
                    bands,
                });
            }
            if track.over() && track.end.is_none() {
                track.end = Some(Instant::now() + after(i));
            }
        }
    };
    device.build_output_stream(
        config,
        fill,
        |err| eprintln!("riggy: sound output: {err}"),
        None,
    )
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
