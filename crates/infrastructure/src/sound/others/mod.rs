//! What other programs play, made quieter while Riggy speaks. PipeWire keeps a second volume for every stream, which works in place of the usual one but is neither shown in the volume settings nor saved.
//!
//! A program of its own does it, `riggy dim`: it makes everything as loud as before as soon as its input is closed, so also when Riggy crashes or is killed.

mod helper;
mod streams;

use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};

use riggy_domain::ports::OtherSounds;
use riggy_domain::settings::Dimming;

use crate::processes::tools;

pub use self::helper::dim_until_the_input_ends;

/// The tools of PipeWire that watch the streams and change them.
const WATCHER: [&str; 2] = ["pw-dump", "--monitor"];
const CHANGER: [&str; 1] = ["pw-cli"];

fn command(words: &[&str]) -> Result<Command, String> {
    let words: Vec<String> = words.iter().map(|&word| word.into()).collect();
    tools::command(&words)
}

pub struct PipeWireStreams {
    wishes: Sender<Option<Dimming>>,
}

impl PipeWireStreams {
    pub fn new() -> Self {
        let (wishes, wished) = mpsc::channel();
        std::thread::spawn(move || fulfil(&wished));
        Self { wishes }
    }
}

impl Default for PipeWireStreams {
    fn default() -> Self {
        Self::new()
    }
}

impl OtherSounds for PipeWireStreams {
    fn is_offered(&self) -> bool {
        command(&WATCHER).is_ok() && command(&CHANGER).is_ok()
    }

    fn dim(&self, dimming: Option<Dimming>) {
        let _ = self.wishes.send(dimming);
    }
}

fn fulfil(wished: &Receiver<Option<Dimming>>) {
    let mut helper: Option<Child> = None;
    while let Ok(wish) = wished.recv() {
        // Only the latest one counts.
        let wish = wished.try_iter().last().unwrap_or(wish);
        let result = match wish {
            Some(dimming) => tell(&mut helper, dimming),
            None => helper.take().map_or(Ok(()), end),
        };
        if let Err(err) = result {
            eprintln!("riggy: other sounds do not get quieter: {err}");
            // Its input closes with it.
            helper = None;
        }
    }
}

/// Tells the helper how much quieter everything has to be, and starts it if it does not run.
fn tell(helper: &mut Option<Child>, dimming: Dimming) -> std::io::Result<()> {
    if let Some(running) = helper
        && running.try_wait()?.is_some()
    {
        *helper = None;
    }
    let helper = match helper {
        Some(helper) => helper,
        None => helper.insert(started()?),
    };
    match &mut helper.stdin {
        Some(input) => writeln!(input, "{}", helper::line(dimming)),
        None => Ok(()),
    }
}

fn started() -> std::io::Result<Child> {
    // This program, even if an update has replaced its file. In a group of its own, since a Ctrl+C in Riggy's terminal would end it too early.
    Command::new("/proc/self/exe")
        .arg("dim")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
}

/// Waits until everything is as loud as before, so that the next helper finds it that way.
fn end(mut helper: Child) -> std::io::Result<()> {
    drop(helper.stdin.take());
    helper.wait().map(|_| ())
}
