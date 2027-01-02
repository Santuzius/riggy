//! The chat of the agents: what they have told the user and given each other to do.

use riggy_domain::history::{Entry, Keeping, Told};
use riggy_domain::ports::{Clock, MessageFile};

pub struct History {
    /// The oldest first.
    entries: Vec<Entry>,
    /// The number of the next entry.
    next: u64,
    keep: Keeping,
    file: Box<dyn MessageFile>,
    clock: Box<dyn Clock>,
}

impl History {
    /// The saved entries that are not too old. What cannot be read stays away from the chat, and Riggy works without it.
    pub fn read(keep: Keeping, file: Box<dyn MessageFile>, clock: Box<dyn Clock>) -> Self {
        let mut history = Self {
            entries: Vec::new(),
            next: 1,
            keep,
            file,
            clock,
        };
        let read = match keep {
            Keeping::Off => history.file.remove(),
            _ => history.file.entries().map(|entries| {
                history.next = entries.last().map_or(1, |last| last.number + 1);
                history.entries = entries;
            }),
        };
        if let Err(err) = read.and_then(|()| history.forget_old().map(drop)) {
            eprintln!("riggy: {err}");
        }
        history
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// Adds what an agent has told. The entry is there even if it could not be saved.
    pub fn add(&mut self, agent: &str, what: Told) -> (Entry, Result<(), String>) {
        let entry = Entry {
            number: self.next,
            at: self.clock.now(),
            agent: agent.into(),
            what,
        };
        self.next += 1;
        self.entries.push(entry.clone());
        let saved = match self.keep {
            Keeping::Off => Ok(()),
            _ => self.file.add(&entry),
        };
        (entry, saved)
    }

    /// Saves the entries for this long from now on, also those that are there already.
    pub fn keep(&mut self, keep: Keeping) -> Result<(), String> {
        if keep == self.keep {
            return Ok(());
        }
        self.keep = keep;
        if keep == Keeping::Off {
            return self.file.remove();
        }
        self.cut();
        self.file.replace(&self.entries)
    }

    /// Lets go of those that are too old, and tells whether there were any.
    pub fn forget_old(&mut self) -> Result<bool, String> {
        let is_shorter = self.cut();
        if is_shorter {
            self.file.replace(&self.entries)?;
        }
        Ok(is_shorter)
    }

    fn cut(&mut self) -> bool {
        let Some(since) = self.keep.since(self.clock.now(), self.clock.midnight()) else {
            return false;
        };
        let before = self.entries.len();
        self.entries.retain(|entry| entry.at >= since);
        self.entries.len() < before
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;

    use super::*;
    use crate::fakes::{FakeClock, FakeMessageFile};

    const DAY: u64 = 24 * 60 * 60;

    fn gave(task: &str) -> Told {
        Told::Gave {
            employee: "Codex".into(),
            task: task.into(),
        }
    }

    fn history(keep: Keeping, file: &FakeMessageFile, clock: &FakeClock) -> History {
        History::read(keep, Box::new(file.clone()), Box::new(clock.clone()))
    }

    fn numbers(entries: &[Entry]) -> Vec<u64> {
        entries.iter().map(|entry| entry.number).collect()
    }

    #[test]
    fn a_restart_goes_on_where_the_last_one_ended() {
        let (file, clock) = (FakeMessageFile::default(), FakeClock::default());
        let mut first = history(Keeping::Days7, &file, &clock);
        first.add("Claude Code", gave("one")).1.unwrap();
        first.add("Claude Code", gave("two")).1.unwrap();
        let mut second = history(Keeping::Days7, &file, &clock);
        assert_eq!(second.entries(), first.entries());
        assert_eq!(second.add("Claude Code", gave("three")).0.number, 3);
    }

    #[test]
    fn old_entries_leave_the_chat_and_the_file() {
        let (file, clock) = (FakeMessageFile::default(), FakeClock::default());
        let mut history = history(Keeping::Day, &file, &clock);
        history.add("Codex", gave("today")).1.unwrap();
        assert_eq!(history.forget_old(), Ok(false));
        clock.0.fetch_add(DAY, Ordering::Relaxed);
        history.add("Codex", gave("tomorrow")).1.unwrap();
        assert_eq!(history.forget_old(), Ok(true));
        assert_eq!(numbers(history.entries()), [2]);
        assert_eq!(numbers(&file.saved().unwrap()), [2]);
    }

    #[test]
    fn nothing_is_saved_while_it_is_off() {
        let (file, clock) = (FakeMessageFile::default(), FakeClock::default());
        let mut history = history(Keeping::Days30, &file, &clock);
        history.add("Codex", gave("saved")).1.unwrap();
        history.keep(Keeping::Off).unwrap();
        history.add("Codex", gave("not saved")).1.unwrap();
        assert_eq!(file.saved(), None);
        assert_eq!(numbers(history.entries()), [1, 2]);

        history.keep(Keeping::Days7).unwrap();
        assert_eq!(numbers(&file.saved().unwrap()), [1, 2]);
    }
}
