//! The wishes of others that this program ends.

use std::io;

use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use signal_hook::iterator::Signals;

/// The wishes that have come since this was made. They no longer end the program by themselves.
pub struct EndSignals(Signals);

impl EndSignals {
    pub fn new() -> io::Result<Self> {
        Signals::new([SIGINT, SIGTERM, SIGHUP]).map(Self)
    }

    /// Returns when the next one comes.
    pub fn wait(&mut self) {
        self.0.forever().next();
    }
}

#[cfg(test)]
mod tests {
    use rustix::process::{Signal, getpid, kill_process};

    use super::*;

    #[test]
    fn a_wish_to_end_is_heard() {
        let mut signals = EndSignals::new().unwrap();
        kill_process(getpid(), Signal::HUP).unwrap();
        signals.wait();
    }
}
