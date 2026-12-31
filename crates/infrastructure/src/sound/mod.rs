//! The loudspeakers. Every text gets a stream of its own, so nothing runs while Riggy is silent.

mod effects;
mod filters;
mod loudness;
pub mod others;
mod tempo;
mod track;

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, OutputCallbackInfo, SampleFormat, SizedSample, StreamConfig};
use riggy_domain::ports::{Playback, SAMPLE_RATE, SoundOutput};
use riggy_domain::speech::{Delivery, Loudness};

use effects::Effect;
use loudness::{Measure, Meter};
use tempo::Tempo;
use track::Track;

pub struct Loudspeakers;

impl SoundOutput for Loudspeakers {
    fn playback(
        &self,
        delivery: Delivery,
        heard: Sender<Loudness>,
    ) -> Result<Box<dyn Playback>, String> {
        let track = Arc::new(Mutex::new(Track::default()));
        let stream =
            stream(track.clone(), heard).map_err(|err| format!("no sound output: {err}"))?;
        Ok(Box::new(Played {
            track,
            tempo: Tempo::new(delivery.tempo),
            effect: Effect::new(delivery.effect, delivery.strength, delivery.noise),
            meter: Meter::new(),
            _stream: stream,
        }))
    }
}

struct Played {
    track: Arc<Mutex<Track>>,
    tempo: Tempo,
    effect: Option<Effect>,
    meter: Meter,
    _stream: cpal::Stream,
}

impl Played {
    /// `samples` are the plain voice: Riggy moves with it, whatever it sounds like.
    fn add(&mut self, samples: Vec<f32>, complete: bool) {
        let mut measures = self.meter.measures(&samples);
        let mut samples = match &mut self.effect {
            Some(effect) => effect.changed(&samples),
            None => samples,
        };
        if let (true, Some(effect)) = (complete, &mut self.effect) {
            let rest = effect.rest();
            measures.extend(self.meter.measures(&vec![0.0; rest.len()]));
            samples.extend(rest);
        }
        let mut track = self.track.lock().unwrap();
        track.samples.append(&mut samples);
        track.measures.extend(measures);
        track.complete = complete;
    }
}

impl Playback for Played {
    fn push(&mut self, samples: &[f32]) {
        let samples = self.tempo.changed(samples);
        self.add(samples, false);
    }

    fn finish(&mut self) {
        let rest = self.tempo.rest();
        self.add(rest, true);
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
