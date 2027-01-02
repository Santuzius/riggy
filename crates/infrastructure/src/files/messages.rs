//! The chat of the agents: one line of JSON per entry, in a file that only this user can read.

use std::fs::OpenOptions;
use std::io::{ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;

use riggy_domain::history::Entry;
use riggy_domain::ports::MessageFile;

use super::replace_private;

pub struct MessagesInFile(PathBuf);

impl MessagesInFile {
    pub fn new(file: PathBuf) -> Self {
        Self(file)
    }

    fn fault(&self, err: impl std::fmt::Display) -> String {
        format!("cannot save the messages in {}: {err}", self.0.display())
    }

    fn create_folder(&self) -> Result<(), String> {
        let folder = self.0.parent().map_or(Ok(()), std::fs::create_dir_all);
        folder.map_err(|err| self.fault(err))
    }
}

fn line(entry: &Entry) -> String {
    let line = serde_json::to_string(entry).expect("an entry has only texts and numbers");
    line + "\n"
}

impl MessageFile for MessagesInFile {
    fn entries(&self) -> Result<Vec<Entry>, String> {
        let bytes = match std::fs::read(&self.0) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => {
                let file = self.0.display();
                return Err(format!("cannot read the messages in {file}: {err}"));
            }
        };
        let text = String::from_utf8_lossy(&bytes);
        let lines = text.lines().filter(|line| !line.is_empty());
        let read: Vec<Option<Entry>> = lines.map(|line| serde_json::from_str(line).ok()).collect();
        let is_damaged = read.contains(&None) || !(text.is_empty() || text.ends_with('\n'));
        let entries: Vec<Entry> = read.into_iter().flatten().collect();
        if is_damaged {
            // After a crash or a full disk a line can be cut off, and the next one would be written to its end.
            self.replace(&entries)?;
        }
        Ok(entries)
    }

    fn add(&self, entry: &Entry) -> Result<(), String> {
        self.create_folder()?;
        let mut options = OpenOptions::new();
        let opened = options.append(true).create(true).mode(0o600).open(&self.0);
        let written = opened.and_then(|mut file| file.write_all(line(entry).as_bytes()));
        written.map_err(|err| self.fault(err))
    }

    fn replace(&self, entries: &[Entry]) -> Result<(), String> {
        self.create_folder()?;
        let text: String = entries.iter().map(line).collect();
        replace_private(&self.0, &text).map_err(|err| self.fault(err))
    }

    fn remove(&self) -> Result<(), String> {
        match std::fs::remove_file(&self.0) {
            Err(err) if err.kind() != ErrorKind::NotFound => {
                let file = self.0.display();
                Err(format!("cannot delete the messages in {file}: {err}"))
            }
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::MetadataExt;

    use riggy_domain::history::Told;

    use super::*;

    fn entry(number: u64) -> Entry {
        Entry {
            number,
            at: 1_798_900_000,
            agent: "Codex".into(),
            what: Told::Gave {
                employee: "OpenCode".into(),
                task: "Two\nlines".into(),
            },
        }
    }

    #[test]
    fn what_is_written_is_read_again_and_private() {
        let folder = std::env::temp_dir().join(format!("riggy-messages-{}", std::process::id()));
        let path = folder.join("state/messages.jsonl");
        let file = MessagesInFile::new(path.clone());
        assert_eq!(file.entries(), Ok(Vec::new()));
        file.remove().unwrap();

        file.add(&entry(1)).unwrap();
        file.add(&entry(2)).unwrap();
        assert_eq!(file.entries(), Ok(vec![entry(1), entry(2)]));
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);

        // The last line was cut off.
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, &text[..text.len() - 9]).unwrap();
        assert_eq!(file.entries(), Ok(vec![entry(1)]));
        file.add(&entry(3)).unwrap();
        assert_eq!(file.entries(), Ok(vec![entry(1), entry(3)]));

        file.replace(&[entry(3)]).unwrap();
        assert_eq!(file.entries(), Ok(vec![entry(3)]));
        assert_eq!(path.metadata().unwrap().mode() & 0o777, 0o600);
        file.remove().unwrap();
        assert!(!path.exists());
        std::fs::remove_dir_all(folder).unwrap();
    }
}
