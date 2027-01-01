//! Gets files from the web. A download that was cut off goes on where it ended, and only files that arrived unharmed get their names.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use aws_lc_rs::digest::{Context, SHA256};
use ureq::http::StatusCode;

/// How long the other side may stay silent.
const SILENCE: Duration = Duration::from_secs(20);
/// How often in a row it may fail without a single new byte.
const ATTEMPTS: u32 = 5;

/// A file as it has to arrive.
pub struct RemoteFile<'a> {
    pub name: &'a str,
    pub size: u64,
    /// Unknown if whoever offers the file does not tell it.
    pub sha256: Option<&'a str>,
}

/// A download of one or more files while it runs.
pub struct Transfer {
    here: AtomicU64,
    is_stopped: AtomicBool,
    /// How long to wait after a fault.
    pause: Duration,
}

/// Why a file has not arrived.
enum Fault {
    /// It may work the next time.
    Network(String),
    Final(String),
}

impl RemoteFile<'_> {
    /// Its name while it is not complete.
    fn part(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.part", self.name))
    }

    /// How many bytes of it are here.
    pub fn present(&self, folder: &Path) -> u64 {
        if folder.join(self.name).exists() {
            return self.size;
        }
        length(&self.part(folder)).min(self.size)
    }
}

impl Transfer {
    /// `here` is how many bytes have arrived earlier.
    pub fn new(here: u64, pause: Duration) -> Self {
        Self {
            here: AtomicU64::new(here),
            is_stopped: AtomicBool::new(false),
            pause,
        }
    }

    /// So many bytes more have arrived earlier.
    pub fn add(&self, here: u64) {
        self.here.fetch_add(here, Ordering::Relaxed);
    }

    pub fn here(&self) -> u64 {
        self.here.load(Ordering::Relaxed)
    }

    pub fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }

    pub fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }

    /// Gets `file` from `address` into `folder`. Ends early when it is stopped.
    pub fn fetch(&self, address: &str, file: &RemoteFile, folder: &Path) -> Result<(), String> {
        let part = file.part(folder);
        let mut failures = 0;
        while length(&part) != file.size {
            let before = length(&part);
            match self.receive(address, file, &part) {
                Ok(()) => {}
                Err(Fault::Final(reason)) => return Err(reason),
                Err(Fault::Network(reason)) => {
                    failures = if length(&part) > before {
                        1
                    } else {
                        failures + 1
                    };
                    if failures == ATTEMPTS {
                        return Err(reason);
                    }
                    std::thread::sleep(self.pause);
                }
            }
            if self.is_stopped() {
                return Ok(());
            }
        }
        let fault = |err: io::Error| format!("cannot keep {}: {err}", file.name);
        if let Some(sha256) = file.sha256
            && digest(&part).map_err(fault)? != sha256
        {
            // Going on with it would never help.
            std::fs::remove_file(&part).map_err(fault)?;
            return Err(format!("{} arrived damaged", file.name));
        }
        std::fs::rename(&part, folder.join(file.name)).map_err(fault)
    }

    /// Adds what is missing to `part`, until it is complete, something fails or the job is stopped.
    fn receive(&self, address: &str, file: &RemoteFile, part: &Path) -> Result<(), Fault> {
        let disk = |err: io::Error| Fault::Final(format!("cannot write {}: {err}", part.display()));
        let network = |reason: String| Fault::Network(format!("the connection failed: {reason}"));
        let mut here = length(part);
        if here > file.size {
            std::fs::remove_file(part).map_err(disk)?;
            here = 0;
        }
        let answer = agent()
            .get(address)
            .header("Range", format!("bytes={here}-"))
            .call()
            .map_err(|err| network(err.to_string()))?;
        let mut kept = OpenOptions::new()
            .append(true)
            .create(true)
            .open(part)
            .map_err(disk)?;
        if answer.status() != StatusCode::PARTIAL_CONTENT && here > 0 {
            // It sends everything from the beginning.
            kept.set_len(0).map_err(disk)?;
            self.here.fetch_sub(here, Ordering::Relaxed);
            here = 0;
        }
        let mut body = answer.into_body().into_reader();
        let mut buffer = vec![0; 1 << 16];
        while here < file.size {
            let read = body
                .read(&mut buffer)
                .map_err(|err| network(err.to_string()))?;
            if self.is_stopped() {
                return Ok(());
            }
            if read == 0 {
                return Err(network("it ended too early".into()));
            }
            kept.write_all(&buffer[..read]).map_err(disk)?;
            here += read as u64;
            self.here.fetch_add(read as u64, Ordering::Relaxed);
        }
        Ok(())
    }
}

/// Creates the folder if it is missing, and sees to it that so many bytes fit into it.
pub fn make_room(folder: &Path, needed: u64) -> Result<(), String> {
    let shown = folder.display();
    std::fs::create_dir_all(folder).map_err(|err| format!("cannot create {shown}: {err}"))?;
    let space =
        rustix::fs::statvfs(folder).map_err(|err| format!("cannot look at {shown}: {err}"))?;
    if space.f_bavail.saturating_mul(space.f_frsize) < needed {
        return Err(format!("there is not enough space in {shown}"));
    }
    Ok(())
}

/// A short text from the web.
pub fn text(address: &str) -> Result<String, String> {
    let fault = |err: ureq::Error| format!("the connection failed: {err}");
    let mut answer = agent().get(address).call().map_err(fault)?;
    let body = answer.body_mut().with_config().limit(1 << 16);
    body.read_to_string().map_err(fault)
}

/// How many bytes are at `address`.
pub fn size(address: &str) -> Result<u64, String> {
    let answer = agent().head(address).call();
    let answer = answer.map_err(|err| format!("the connection failed: {err}"))?;
    let length = answer.headers().get("Content-Length");
    length
        .and_then(|length| length.to_str().ok()?.parse().ok())
        .ok_or_else(|| "the size of the file is not told".into())
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(SILENCE))
        .timeout_per_read(Some(SILENCE))
        .build()
        .into()
}

/// The length of a file, 0 if there is none.
fn length(file: &Path) -> u64 {
    std::fs::metadata(file).map_or(0, |data| data.len())
}

/// The SHA-256 of a file in hexadecimal digits.
fn digest(file: &Path) -> io::Result<String> {
    let mut file = File::open(file)?;
    let mut context = Context::new(&SHA256);
    let mut buffer = vec![0; 1 << 20];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            let digest = context.finish();
            return Ok(digest.as_ref().iter().map(|b| format!("{b:02x}")).collect());
        }
        context.update(&buffer[..read]);
    }
}
