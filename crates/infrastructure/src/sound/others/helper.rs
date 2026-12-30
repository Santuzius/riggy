//! The program that makes the others quieter. It lives as long as they are to be quiet.

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use riggy_domain::settings::Dimming;
use rustix::process::getppid;
use serde_json::Deserializer;

use super::streams::{Object, Streams};
use super::{CHANGER, WATCHER, command};
use crate::processes::child::bound_child;

/// How long it takes from the full volume to silence. Back up it goes more slowly, as nothing waits for it.
const DOWN: Duration = Duration::from_millis(500);
const UP: Duration = Duration::from_millis(1200);
/// One step of the volume on its way.
const STEP: Duration = Duration::from_millis(20);
/// How long `pw-cli` may take for the last volumes.
const LAST_WORDS: Duration = Duration::from_millis(100);
/// How long to wait while nothing changes.
const REST: Duration = Duration::from_secs(3600);

enum News {
    /// Riggy wants everything to be this much quieter.
    Wish(Dimming),
    /// Riggy has finished, or is gone.
    End,
    Objects(Vec<Object>),
    /// PipeWire is gone, and all streams with it.
    Lost,
}

/// What Riggy tells this program.
pub(super) fn line(Dimming { strength, calls }: Dimming) -> String {
    format!("{strength} {calls}")
}

fn wish(line: &str) -> Option<Dimming> {
    let (strength, calls) = line.trim().split_once(' ')?;
    Some(Dimming {
        strength: strength.parse::<f32>().ok()?.clamp(0.0, 1.0),
        calls: calls.parse().ok()?,
    })
}

/// Makes what other programs play quieter as the last line of `wishes` says, and as loud as before when it ends. The program that has started this one is Riggy.
pub fn dim_until_the_input_ends(wishes: impl BufRead + Send + 'static) -> Result<(), String> {
    let riggy = getppid().map_or(0, |pid| pid.as_raw_nonzero().get().cast_unsigned());
    let mut watcher = started(&WATCHER)?;
    let mut changer = started(&CHANGER)?;
    let output = watcher.stdout.take().ok_or("pw-dump has no output")?;
    let mut input = changer.stdin.take().ok_or("pw-cli has no input")?;
    // It repeats everything.
    let mut echo = changer.stdout.take().ok_or("pw-cli has no output")?;
    std::thread::spawn(move || std::io::copy(&mut echo, &mut std::io::sink()));

    let (news, told) = mpsc::channel();
    let watching = news.clone();
    std::thread::spawn(move || watch(BufReader::new(output), &watching));
    std::thread::spawn(move || {
        for line in wishes.lines().map_while(Result::ok) {
            if let Some(dimming) = wish(&line) {
                let _ = news.send(News::Wish(dimming));
            }
        }
        let _ = news.send(News::End);
    });

    let mut streams = Streams::new(riggy);
    let (mut present, mut wanted): (f32, f32) = (0.0, 0.0);
    let mut is_ending = false;
    let mut moved = Instant::now();
    loop {
        let is_busy = present != wanted || streams.need_volumes(Instant::now());
        if is_ending && present == wanted {
            break;
        }
        match told.recv_timeout(if is_busy { STEP } else { REST }) {
            Ok(News::Wish(Dimming { strength, calls })) => {
                wanted = strength;
                streams.include_calls(calls);
            }
            Ok(News::End) => (wanted, is_ending) = (0.0, true),
            Ok(News::Objects(objects)) => streams.learn(objects, Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Ok(News::Lost) | Err(RecvTimeoutError::Disconnected) => break,
        }
        if !is_busy {
            // It has rested until now.
            moved = Instant::now();
        }
        let now = Instant::now();
        if now >= moved + STEP || streams.need_volumes(now) {
            present = nearer(present, wanted, now - moved);
            moved = now;
            input
                .write_all(streams.dimmed(present).as_bytes())
                .map_err(|err| format!("pw-cli: {err}"))?;
        }
    }
    // It forgets what it has not passed on yet when it quits.
    std::thread::sleep(LAST_WORDS);
    let _ = writeln!(input, "quit");
    let _ = changer.wait();
    let _ = watcher.kill();
    let _ = watcher.wait();
    Ok(())
}

fn started(words: &[&str]) -> Result<Child, String> {
    let mut command = command(words)?;
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    bound_child(&mut command).map_err(|err| format!("{}: {err}", words[0]))
}

/// Reads one list after the other, each of what has changed.
fn watch(output: impl BufRead, news: &Sender<News>) {
    for objects in Deserializer::from_reader(output).into_iter() {
        match objects {
            Ok(objects) => {
                let _ = news.send(News::Objects(objects));
            }
            Err(err) => {
                eprintln!("riggy: cannot read what pw-dump says: {err}");
                break;
            }
        }
    }
    let _ = news.send(News::Lost);
}

/// How much quieter everything is after this time on the way from `present` to `wanted`.
fn nearer(present: f32, wanted: f32, time: Duration) -> f32 {
    let way = |whole: Duration| time.as_secs_f32() / whole.as_secs_f32();
    if wanted > present {
        (present + way(DOWN)).min(wanted)
    } else {
        (present - way(UP)).max(wanted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_volume_goes_down_faster_than_up() {
        assert_eq!(nearer(0.0, 0.4, DOWN / 10), 0.1);
        assert_eq!(nearer(0.0, 0.4, DOWN), 0.4);
        assert!((nearer(0.4, 0.0, UP / 10) - 0.3).abs() < 1e-6);
        assert_eq!(nearer(0.4, 0.0, UP), 0.0);
    }

    #[test]
    fn a_wish_arrives_as_it_was_told() {
        let dimming = Dimming {
            strength: 0.4,
            calls: true,
        };
        assert_eq!(wish(&line(dimming)), Some(dimming));
        assert_eq!(wish(""), None);
    }

    #[test]
    fn every_list_of_changes_is_told_at_once() {
        let (news, told) = mpsc::channel();
        let output = "[\n  { \"id\": 3, \"type\": \"x\", \"info\": null }\n]\n[]\n[ {";
        watch(output.as_bytes(), &news);
        let lists = told.try_iter().filter_map(|news| match news {
            News::Objects(objects) => Some(objects.len()),
            _ => None,
        });
        assert_eq!(lists.collect::<Vec<_>>(), [1, 0]);
    }
}
