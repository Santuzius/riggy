//! What Riggy asks a speech server for, over HTTP.

use std::io::Read;
use std::time::Duration;

use riggy_domain::ports::SAMPLE_RATE;
use riggy_domain::speech::Utterance;
use serde_json::{Value, json};

fn agent(limit: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .build()
        .into()
}

pub(super) fn answers(address: &str) -> bool {
    agent(Duration::from_secs(1))
        .get(format!("{address}/health"))
        .call()
        .is_ok()
}

pub(super) fn server_voices(address: &str) -> Vec<String> {
    let answer = agent(Duration::from_secs(2))
        .get(format!("{address}/v1/audio/voices"))
        .call();
    let body = answer
        .ok()
        .and_then(|mut answer| answer.body_mut().read_json::<Value>().ok())
        .unwrap_or_default();
    // Either {"voices": [{"name": …}]} or a plain list, with names or objects.
    let list = body
        .get("voices")
        .unwrap_or(&body)
        .as_array()
        .cloned()
        .unwrap_or_default();
    list.iter()
        .filter_map(|voice| voice.as_str().or(voice["name"].as_str()))
        .map(str::to_owned)
        .collect()
}

/// With the same seed the same text always sounds the same, so the next one is only for a text of which nothing was heard.
const SEEDS: [u32; 3] = [2, 3, 4];
/// Samples below this are silence. What the model returns instead of a text it has skipped is much quieter.
const AUDIBLE: f32 = 0.01;

/// Speaks the text. Now and then the model returns only silence for a short one; then it is asked again.
pub(super) fn speech(
    address: &str,
    utterance: &Utterance,
    samples: &mut dyn FnMut(&[f32]) -> bool,
) -> Result<(), String> {
    for seed in SEEDS {
        let mut is_done = false;
        spoken_with(seed, address, utterance, &mut |piece| {
            let is_wanted = samples(piece);
            is_done |= !is_wanted || piece.iter().any(|sample| sample.abs() > AUDIBLE);
            is_wanted
        })?;
        if is_done {
            return Ok(());
        }
    }
    Err("the speech server returns only silence".into())
}

fn spoken_with(
    seed: u32,
    address: &str,
    utterance: &Utterance,
    samples: &mut dyn FnMut(&[f32]) -> bool,
) -> Result<(), String> {
    let mut body = json!({
        "input": utterance.text,
        "language": utterance.language.name(),
        "instructions": "Speak in a calm, neutral, matter-of-fact tone. Do not laugh.",
        "temperature": 0.6,
        "subtalker_temperature": 0.6,
        "seed": seed,
        "response_format": "pcm",
    });
    if !utterance.voice.is_empty() {
        body["voice"] = utterance.voice.as_str().into();
    }
    let answer = agent(Duration::from_secs(300))
        .post(format!("{address}/v1/audio/speech"))
        .send_json(body)
        .map_err(|err| format!("the speech server at {address} refused it: {err}"))?;
    let mut sound = answer.into_body().into_reader();
    // 16-bit samples; a piece may end in the middle of one.
    let mut buffer = vec![0u8; SAMPLE_RATE as usize / 5];
    let mut held = 0;
    loop {
        let read = sound
            .read(&mut buffer[held..])
            .map_err(|err| format!("the speech server stopped: {err}"))?;
        if read == 0 {
            return Ok(());
        }
        let filled = held + read;
        let (pairs, rest) = buffer[..filled].as_chunks::<2>();
        let piece: Vec<f32> = pairs
            .iter()
            .map(|pair| f32::from(i16::from_le_bytes(*pair)) / 32768.0)
            .collect();
        held = rest.len();
        if !samples(&piece) {
            return Ok(());
        }
        buffer.copy_within(filled - held..filled, 0);
    }
}
