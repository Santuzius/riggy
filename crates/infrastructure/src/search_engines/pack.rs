//! SearXNG as a part of its own: fetched when the user wants it, and updated apart from Riggy, since it has to follow the search engines whenever they change their pages.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use riggy_domain::ports::SearchDownload;
use riggy_domain::search::{SearchProgram, Update};
use ruzstd::decoding::StreamingDecoder;
use serde::Deserialize;

use super::trial;
use crate::download::{self, RemoteFile, Transfer, make_room};

/// The release whose files a workflow of Riggy's repository renews (`.github/workflows/search.yml`).
const SOURCE: &str = "https://github.com/Santuzius/riggy/releases/download/searxng";
/// Names the newest version and carries Riggy's signature.
const LIST: &str = "searxng.json";
/// Whose signature counts. The other half of the key is a secret of the repository.
const KEY: &str = include_str!("pack.pub");
/// The kind of pack this Riggy understands.
const FORMAT: u32 = 1;
/// The program in the pack.
const PROGRAM: &str = "searxng-run";
/// How long until Riggy looks by itself again.
const LOOK: Duration = Duration::from_secs(24 * 60 * 60);
/// So much bigger than its pack is what is in it, together with the pack.
const UNPACKED: u64 = 6;

pub struct SearchPack {
    source: Source,
    /// The one that has come with the system, which looks after its updates too.
    of_system: Option<PathBuf>,
    /// Has a folder for each version.
    folder: PathBuf,
    /// Where a new version is tried.
    trial: PathBuf,
    /// The one that runs or has ended last.
    job: Mutex<Option<Arc<Job>>>,
    /// Held by the job at work, so that a stopped one has let go of the files before the next one takes them.
    at_work: Arc<Mutex<()>>,
}

#[derive(Clone)]
struct Source {
    address: String,
    key: Vec<u8>,
    /// How long to wait after a fault.
    pause: Duration,
}

struct Job {
    source: Source,
    folder: PathBuf,
    trial: PathBuf,
    state: Mutex<Update>,
    transfer: Transfer,
}

/// What the web says, with the signature of exactly this text in hexadecimal digits.
#[derive(Deserialize)]
struct Signed {
    pack: String,
    signature: String,
}

/// The newest version.
#[derive(Deserialize)]
struct Pack {
    /// Another part of Riggy would have the same signature.
    program: String,
    format: u32,
    /// The day it was made, as in "2027.01.31", so the later one is also the greater one.
    version: String,
    size: u64,
    sha256: String,
}

impl SearchPack {
    pub fn new(of_system: Option<PathBuf>, folder: PathBuf, trial: PathBuf) -> Self {
        let source = Source {
            address: SOURCE.into(),
            key: bytes(KEY.trim()).expect("a test reads it"),
            pause: Duration::from_secs(3),
        };
        Self::from(source, of_system, folder, trial)
    }

    fn from(source: Source, of_system: Option<PathBuf>, folder: PathBuf, trial: PathBuf) -> Self {
        Self {
            source,
            of_system,
            folder,
            trial,
            job: Mutex::default(),
            at_work: Arc::default(),
        }
    }

    /// The program that answers searches, if there is one.
    pub fn program(&self) -> Option<PathBuf> {
        self.of_system
            .clone()
            .or_else(|| newest(&self.folder).map(|version| self.folder.join(version).join(PROGRAM)))
    }

    /// Deletes the versions that a newer one has replaced. None of them may run.
    pub(super) fn tidy(&self) {
        let mut versions = versions(&self.folder);
        versions.sort();
        versions.pop();
        for version in versions {
            if let Err(err) = std::fs::remove_dir_all(self.folder.join(&version)) {
                eprintln!("riggy: cannot delete SearXNG {version}: {err}");
            }
        }
    }

    /// Says when it was asked for a new version last.
    fn asked(&self) -> PathBuf {
        self.folder.join("asked")
    }

    /// Whether that was long ago, as it is after a clock was set back.
    fn is_due(&self) -> bool {
        let asked = self.asked().metadata().and_then(|data| data.modified());
        asked.map_or(true, |at| at.elapsed().map_or(true, |time| time >= LOOK))
    }
}

impl SearchDownload for SearchPack {
    fn state(&self) -> SearchProgram {
        if self.of_system.is_some() {
            return SearchProgram::OfSystem;
        }
        let job = self.job.lock().unwrap();
        let update = match job.as_ref().map_or(Update::None, |job| job.state()) {
            // By now there may be a newer one.
            Update::Newest if self.is_due() => Update::None,
            update => update,
        };
        SearchProgram::Own {
            version: newest(&self.folder),
            update,
        }
    }

    fn start(&self) {
        let mut present = self.job.lock().unwrap();
        let is_at_work = |job: &Arc<Job>| job.state().is_running() && !job.transfer.is_stopped();
        if self.of_system.is_some() || present.as_ref().is_some_and(is_at_work) {
            return;
        }
        let job = Arc::new(Job {
            source: self.source.clone(),
            folder: self.folder.clone(),
            trial: self.trial.clone(),
            state: Mutex::new(Update::Asking),
            transfer: Transfer::new(0, self.source.pause),
        });
        *present = Some(job.clone());
        let at_work = self.at_work.clone();
        let asked = self.asked();
        std::thread::spawn(move || {
            let _alone = at_work.lock();
            let _ = std::fs::create_dir_all(&job.folder);
            let _ = std::fs::write(asked, "");
            let end = job.run().unwrap_or_else(|reason| {
                eprintln!("riggy: download of SearXNG: {reason}");
                Update::Failed(reason)
            });
            *job.state.lock().unwrap() = end;
        });
    }

    fn stop(&self) {
        if let Some(job) = &*self.job.lock().unwrap() {
            job.transfer.stop();
        }
    }

    fn keep_new(&self) {
        if self.is_due() && newest(&self.folder).is_some() {
            self.start();
        }
    }
}

impl Job {
    fn state(&self) -> Update {
        match self.state.lock().unwrap().clone() {
            state if state.is_running() && self.transfer.is_stopped() => Update::None,
            Update::Coming { whole, .. } => Update::Coming {
                here: self.transfer.here(),
                whole,
            },
            state => state,
        }
    }

    fn is_now(&self, state: Update) {
        *self.state.lock().unwrap() = state;
    }

    /// Gets the newest version unless it is here, and returns how that has ended.
    fn run(&self) -> Result<Update, String> {
        let pack = self.source.newest()?;
        if newest(&self.folder).is_some_and(|present| present >= pack.version) {
            return Ok(Update::Newest);
        }
        let name = format!("searxng-{}-x86_64.tar.zst", pack.version);
        let file = RemoteFile {
            name: &name,
            size: pack.size,
            sha256: &pack.sha256,
        };
        self.forget_others(&name);
        make_room(&self.folder, pack.size.saturating_mul(UNPACKED))?;
        let transfer = &self.transfer;
        transfer.add(file.present(&self.folder));
        self.is_now(Update::Coming {
            here: 0,
            whole: pack.size,
        });
        let archive = self.folder.join(&name);
        if !archive.exists() {
            transfer.fetch(&self.source.address, &file, &self.folder)?;
        }
        if transfer.is_stopped() {
            return Ok(Update::None);
        }
        self.is_now(Update::Trying);
        let new = self.folder.join("new");
        let end = self.unpacked(&archive, &new, &pack.version);
        let _ = std::fs::remove_dir_all(&new);
        let _ = std::fs::remove_file(&archive);
        end.map(|()| Update::Newest)
    }

    /// The version gets its folder only once it has started, so one that does not work never takes the place of one that does.
    fn unpacked(&self, archive: &Path, new: &Path, version: &str) -> Result<(), String> {
        let fault = |err: std::io::Error| format!("cannot unpack version {version}: {err}");
        if new.exists() {
            std::fs::remove_dir_all(new).map_err(fault)?;
        }
        let packed = std::io::BufReader::new(std::fs::File::open(archive).map_err(fault)?);
        let tar = StreamingDecoder::new(packed)
            .map_err(|err| format!("cannot unpack version {version}: {err}"))?;
        tar::Archive::new(tar).unpack(new).map_err(fault)?;
        trial(&new.join(PROGRAM), &self.trial)
            .map_err(|reason| format!("version {version} does not work here: {reason}"))?;
        // Its folder must not get its name before its files are really on the disk.
        let folder = std::fs::File::open(&self.folder).map_err(fault)?;
        rustix::fs::syncfs(&folder).map_err(|err| fault(err.into()))?;
        std::fs::rename(new, self.folder.join(version)).map_err(fault)
    }

    /// Deletes what an earlier download of another version has left.
    fn forget_others(&self, name: &str) {
        for file in names(&self.folder) {
            if file.starts_with("searxng-") && !file.starts_with(name) {
                let _ = std::fs::remove_file(self.folder.join(file));
            }
        }
    }
}

impl Source {
    /// The newest version there is, if it is from Riggy.
    fn newest(&self) -> Result<Pack, String> {
        let list = download::text(&format!("{}/{LIST}", self.address))?;
        let unreadable = |_| "the list of versions cannot be read".to_owned();
        let signed: Signed = serde_json::from_str(&list).map_err(unreadable)?;
        let key = UnparsedPublicKey::new(&ED25519, &self.key);
        let signature = bytes(&signed.signature).unwrap_or_default();
        key.verify(signed.pack.as_bytes(), &signature)
            .map_err(|_| "it is not signed by Riggy")?;
        let pack: Pack = serde_json::from_str(&signed.pack).map_err(unreadable)?;
        if pack.program != "searxng" || !is_version(&pack.version) {
            return Err("the list of versions is not for SearXNG".into());
        }
        if pack.format != FORMAT {
            return Err("the newest version needs a newer Riggy".into());
        }
        Ok(pack)
    }
}

/// The newest version in `folder`.
fn newest(folder: &Path) -> Option<String> {
    versions(folder).into_iter().max()
}

fn versions(folder: &Path) -> Vec<String> {
    let mut names = names(folder);
    names.retain(|name| is_version(name));
    names
}

fn names(folder: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// Whether it is a day such as "2027.01.31".
fn is_version(name: &str) -> bool {
    let is_right = |(place, letter): (usize, u8)| match place {
        4 | 7 => letter == b'.',
        _ => letter.is_ascii_digit(),
    };
    name.len() == 10 && name.bytes().enumerate().all(is_right)
}

/// What hexadecimal digits stand for.
fn bytes(digits: &str) -> Option<Vec<u8>> {
    let pairs = digits.as_bytes().chunks(2);
    pairs
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Instant;

    use aws_lc_rs::digest::{SHA256, digest};
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
    use ruzstd::encoding::{CompressionLevel, compress_to_vec};

    use super::*;

    /// Listens like SearXNG.
    const WORKS: &str = "#!/bin/sh\nexec python3 -c 'import os, socket, time\ns = socket.socket(socket.AF_UNIX)\ns.bind(os.environ[\"SEARXNG_BIND_ADDRESS\"].removeprefix(\"unix://\"))\ns.listen()\ntime.sleep(60)'\n";
    const BROKEN: &str = "#!/bin/sh\nexit 1\n";

    /// Names with what is in them.
    type Files = Vec<(String, Vec<u8>)>;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn key(seed: u8) -> Ed25519KeyPair {
        Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap()
    }

    /// The files of a release: the list, signed with `key`, and the pack with this program.
    fn release(version: &str, program: &str, key: &Ed25519KeyPair) -> Files {
        let mut tar = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o755);
        header.set_size(program.len() as u64);
        tar.append_data(&mut header, PROGRAM, program.as_bytes())
            .unwrap();
        let tar = tar.into_inner().unwrap();
        let packed = compress_to_vec(&tar[..], CompressionLevel::Fastest);
        let pack = serde_json::json!({ "program": "searxng", "format": 1, "version": version, "size": packed.len(), "sha256": hex(digest(&SHA256, &packed).as_ref()) }).to_string();
        let signature = hex(key.sign(pack.as_bytes()).as_ref());
        let list = serde_json::json!({ "pack": pack, "signature": signature }).to_string();
        let name = format!("searxng-{version}-x86_64.tar.zst");
        vec![(LIST.into(), list.into()), (name, packed)]
    }

    /// Where a server offers `files`, which may change later.
    fn server(files: &Arc<Mutex<Files>>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let files = files.clone();
        std::thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let request = BufReader::new(client.try_clone().unwrap());
                let lines = request.lines().map_while(Result::ok);
                let lines: Vec<_> = lines.take_while(|line| !line.is_empty()).collect();
                let wanted = lines[0].split([' ', '/']).nth(2).unwrap();
                let files = files.lock().unwrap();
                let file = files.iter().find(|(name, _)| name == wanted);
                let (status, body) =
                    file.map_or(("404 Not Found", &[][..]), |(_, body)| ("200 OK", body));
                let length = body.len();
                let _ = write!(
                    client,
                    "HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
                );
                let _ = client.write_all(body);
            }
        });
        address
    }

    struct Scene {
        pack: SearchPack,
        files: Arc<Mutex<Files>>,
        root: PathBuf,
    }

    impl Scene {
        fn new(test: &str) -> Self {
            let root = std::env::temp_dir().join(format!("riggy-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let files = Arc::default();
            let source = Source {
                address: server(&files),
                key: key(1).public_key().as_ref().into(),
                pause: Duration::from_millis(1),
            };
            let pack = SearchPack::from(source, None, root.join("search"), root.join("trial"));
            Self { pack, files, root }
        }

        /// How looking for a new version ends.
        fn updated(&self) -> (Option<String>, Update) {
            self.pack.start();
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                match self.pack.state() {
                    SearchProgram::Own { version, update } if !update.is_running() => {
                        return (version, update);
                    }
                    state => assert!(Instant::now() < until, "{state:?}"),
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }

        fn offer(&self, version: &str, program: &str, signer: u8) {
            *self.files.lock().unwrap() = release(version, program, &key(signer));
        }
    }

    impl Drop for Scene {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn a_new_version_takes_the_place_of_the_old_one_only_if_it_works() {
        if std::process::Command::new("python3")
            .arg("--version")
            .output()
            .is_err()
        {
            eprintln!("Without Python this is not tested.");
            return;
        }
        let scene = Scene::new("pack");
        scene.pack.keep_new();
        let nothing = SearchProgram::Own {
            version: None,
            update: Update::None,
        };
        // Riggy fetches nothing by itself that the user has not wanted once.
        assert_eq!(scene.pack.state(), nothing);
        assert_eq!(scene.pack.program(), None);

        let first = Some("2027.01.01".to_owned());
        scene.offer("2027.01.01", WORKS, 1);
        assert_eq!(scene.updated(), (first.clone(), Update::Newest));
        assert_eq!(scene.updated(), (first.clone(), Update::Newest));

        scene.offer("2027.01.08", BROKEN, 1);
        let (version, update) = scene.updated();
        assert_eq!(version, first);
        assert!(matches!(update, Update::Failed(reason) if reason.contains("does not work here")));

        scene.offer("2027.01.15", WORKS, 1);
        assert_eq!(scene.updated().0.unwrap(), "2027.01.15");
        // An older one never comes back.
        scene.offer("2027.01.08", WORKS, 1);
        assert_eq!(scene.updated().0.unwrap(), "2027.01.15");
        // Another day.
        let asked = std::fs::File::open(scene.pack.asked()).unwrap();
        asked
            .set_modified(std::time::SystemTime::now() - LOOK)
            .unwrap();
        let is_known = || {
            let state = scene.pack.state();
            !matches!(state, SearchProgram::Own { update, .. } if update == Update::None)
        };
        assert!(!is_known());
        scene.pack.keep_new();
        assert!(is_known());
        scene.updated();
        scene.pack.tidy();
        let mut left = names(&scene.pack.folder);
        left.sort();
        assert_eq!(left, ["2027.01.15", "asked"]);
        assert!(scene.pack.program().unwrap().exists());
    }

    #[test]
    fn nothing_is_taken_that_riggy_has_not_signed() {
        let scene = Scene::new("unsigned");
        scene.offer("2027.01.01", WORKS, 2);
        let refused = |reason: &str| {
            let (version, update) = scene.updated();
            assert_eq!(version, None);
            assert!(
                matches!(&update, Update::Failed(why) if why.contains(reason)),
                "{update:?}"
            );
        };
        refused("not signed");
        // The right list with another pack.
        scene.offer("2027.01.01", WORKS, 1);
        *scene.files.lock().unwrap()[1].1.last_mut().unwrap() ^= 1;
        refused("damaged");
        scene.files.lock().unwrap().clear();
        refused("connection failed");
    }

    #[test]
    fn the_key_and_the_versions_can_be_read() {
        assert_eq!(bytes(KEY.trim()).unwrap().len(), 32);
        assert!(is_version("2027.01.31"));
        for wrong in ["2027.1.31", "../../../a", "2027-01-31", "new"] {
            assert!(!is_version(wrong));
        }
    }
}
