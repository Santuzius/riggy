//! Parts of Riggy that are fetched when the user wants them, and updated apart from Riggy, since they have to follow websites whenever those change.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use riggy_domain::packs::{PackState, Present, Update};
use riggy_domain::ports::PackDownload;
use ruzstd::decoding::StreamingDecoder;
use serde::Deserialize;

use crate::download::{self, RemoteFile, Transfer, make_room};

/// How long until Riggy looks by itself again.
const LOOK: Duration = Duration::from_secs(24 * 60 * 60);
/// How long to wait after a fault.
const PAUSE: Duration = Duration::from_secs(3);
/// So much bigger than its pack is what is in it, together with the pack.
const UNPACKED: u64 = 6;

/// Whether what is in this folder works here.
type Trial = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;

/// What a pack holds and where it comes from.
#[derive(Clone)]
pub(crate) struct Origin {
    /// The first word of its files.
    pub key: &'static str,
    /// As people know it.
    pub name: &'static str,
    pub source: Source,
    /// Whether the system has something that does the same. The system keeps that up to date, so it is always preferred.
    pub is_needless: fn() -> bool,
    pub trial: Trial,
    /// An old version may still run when a new one comes, so it goes only with [`Pack::tidy`].
    pub runs: bool,
}

#[derive(Clone)]
pub(crate) enum Source {
    Riggy(Release),
    /// The makers themselves offer it, as a zip archive. Only the encrypted connection to them proves that it is theirs.
    Makers(Arc<dyn Fn() -> Result<Newest, String> + Send + Sync>),
}

/// A release on GitHub whose files a workflow renews. The list in it, `<key>.json`, names the newest version and carries Riggy's signature.
#[derive(Clone)]
pub(crate) struct Release {
    pub address: String,
    /// The kind of pack this Riggy understands.
    pub format: u32,
    /// How the names of its files end.
    pub ending: &'static str,
    /// Whose signature counts, in hexadecimal digits. The other half of the key is a secret of the repository.
    pub signer: String,
}

/// The newest version there is, and where.
pub(crate) struct Newest {
    /// Numbers with dots between them, of which the later version has the greater ones.
    pub version: String,
    pub address: String,
    pub size: u64,
    pub sha256: Option<String>,
}

/// What has come with the system.
#[derive(Clone)]
pub(crate) struct OfSystem {
    program: PathBuf,
    /// The day it was made, written like a version, if its path tells.
    version: Option<String>,
}

pub struct Pack {
    origin: Origin,
    /// In use until Riggy has fetched a newer one.
    of_system: Option<OfSystem>,
    /// Has a folder for each version.
    folder: PathBuf,
    /// After a fault.
    pause: Duration,
    /// The one that runs or has ended last.
    job: Mutex<Option<Arc<Job>>>,
    /// Held by the job at work, so that a stopped one has let go of the files before the next one takes them.
    at_work: Arc<Mutex<()>>,
}

struct Job {
    origin: Origin,
    folder: PathBuf,
    /// The version in use when it began, if that is known.
    present: Option<String>,
    state: Mutex<Update>,
    transfer: Transfer,
}

/// What the web says, with the signature of exactly this text in hexadecimal digits.
#[derive(Deserialize)]
struct Signed {
    pack: String,
    signature: String,
}

/// The newest version in a release of Riggy.
#[derive(Deserialize)]
struct Version {
    /// Another part of Riggy would have the same signature.
    program: String,
    format: u32,
    /// The day it was made, as in "2027.01.31", maybe with the time, so the later one is also the greater one.
    version: String,
    size: u64,
    sha256: String,
}

impl Pack {
    pub(crate) fn new(origin: Origin, of_system: Option<PathBuf>, folder: PathBuf) -> Self {
        Self {
            origin,
            of_system: of_system.map(OfSystem::new),
            folder,
            pause: PAUSE,
            job: Mutex::default(),
            at_work: Arc::default(),
        }
    }

    /// The one that has come with the system.
    pub(crate) fn of_system(&self) -> Option<&Path> {
        self.of_system.as_ref().map(|it| it.program.as_path())
    }

    /// The folder with the newest version that Riggy has fetched, unless the system has a newer one.
    pub fn present(&self) -> Option<PathBuf> {
        self.fetched().map(|version| self.folder.join(version))
    }

    fn fetched(&self) -> Option<String> {
        if (self.origin.is_needless)() {
            return None;
        }
        let of_system = self.version_of_system().map(|version| numbers(version));
        newest(&self.folder).filter(|version| of_system < Some(numbers(version)))
    }

    fn version_of_system(&self) -> Option<&String> {
        self.of_system.as_ref()?.version.as_ref()
    }

    /// Deletes the versions that a newer one has replaced. None of them may run.
    pub(crate) fn tidy(&self) {
        tidy(&self.folder, self.origin.name, self.fetched().as_deref());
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

impl PackDownload for Pack {
    fn state(&self) -> PackState {
        let job = self.job.lock().unwrap();
        let update = match job.as_ref().map_or(Update::None, |job| job.state()) {
            // By now there may be a newer one.
            Update::Newest if self.is_due() => Update::None,
            update => update,
        };
        let present = match self.fetched() {
            Some(version) => Present::Fetched(version),
            None if self.of_system.is_some() || (self.origin.is_needless)() => Present::OfSystem,
            None => Present::Missing,
        };
        PackState { present, update }
    }

    fn start(&self) {
        let mut present = self.job.lock().unwrap();
        let is_at_work = |job: &Arc<Job>| job.state().is_running() && !job.transfer.is_stopped();
        if present.as_ref().is_some_and(is_at_work) {
            return;
        }
        let job = Arc::new(Job {
            origin: self.origin.clone(),
            folder: self.folder.clone(),
            present: self.fetched().or_else(|| self.version_of_system().cloned()),
            state: Mutex::new(Update::Asking),
            transfer: Transfer::new(0, self.pause),
        });
        *present = Some(job.clone());
        let at_work = self.at_work.clone();
        let asked = self.asked();
        std::thread::spawn(move || {
            let _alone = at_work.lock();
            let _ = std::fs::create_dir_all(&job.folder);
            let _ = std::fs::write(asked, "");
            let end = job.run().unwrap_or_else(|reason| {
                eprintln!("riggy: download of {}: {reason}", job.origin.name);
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
        if self.is_due() && self.state().present != Present::Missing {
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
        let pack = self.origin.newest()?;
        if !is_version(&pack.version) {
            return Err(format!(
                "the list of versions is not for {}",
                self.origin.name
            ));
        }
        let present = self.present.as_ref().map(|version| numbers(version));
        if present >= Some(numbers(&pack.version)) {
            return Ok(Update::Newest);
        }
        let ending = self.origin.ending();
        let name = format!("{}-{}{ending}", self.origin.key, pack.version);
        let file = RemoteFile {
            name: &name,
            size: pack.size,
            sha256: pack.sha256.as_deref(),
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
            transfer.fetch(&pack.address, &file, &self.folder)?;
        }
        if transfer.is_stopped() {
            return Ok(Update::None);
        }
        self.is_now(Update::Trying);
        let new = self.folder.join("new");
        let end = self.unpacked(&archive, &new, &pack.version);
        let _ = std::fs::remove_dir_all(&new);
        let _ = std::fs::remove_file(&archive);
        end?;
        if !self.origin.runs {
            tidy(&self.folder, self.origin.name, Some(&pack.version));
        }
        Ok(Update::Newest)
    }

    /// The version gets its folder only once it was tried, so one that does not work never takes the place of one that does.
    fn unpacked(&self, archive: &Path, new: &Path, version: &str) -> Result<(), String> {
        let fault = |err: std::io::Error| format!("cannot unpack version {version}: {err}");
        if new.exists() {
            std::fs::remove_dir_all(new).map_err(fault)?;
        }
        let packed = std::io::BufReader::new(std::fs::File::open(archive).map_err(fault)?);
        match self.origin.source {
            Source::Riggy(_) => {
                let tar = StreamingDecoder::new(packed)
                    .map_err(|err| format!("cannot unpack version {version}: {err}"))?;
                tar::Archive::new(tar).unpack(new).map_err(fault)?;
            }
            // Each file in it has a checksum.
            Source::Makers(_) => zip::ZipArchive::new(packed)
                .and_then(|mut zip| zip.extract(new))
                .map_err(|err| fault(err.into()))?,
        }
        (self.origin.trial)(new)
            .map_err(|reason| format!("version {version} does not work here: {reason}"))?;
        // Its folder must not get its name before its files are really on the disk.
        let folder = std::fs::File::open(&self.folder).map_err(fault)?;
        rustix::fs::syncfs(&folder).map_err(|err| fault(err.into()))?;
        std::fs::rename(new, self.folder.join(version)).map_err(fault)
    }

    /// Deletes what an earlier download of another version has left.
    fn forget_others(&self, name: &str) {
        let start = format!("{}-", self.origin.key);
        for file in names(&self.folder) {
            if file.starts_with(&start) && !file.starts_with(name) {
                let _ = std::fs::remove_file(self.folder.join(file));
            }
        }
    }
}

impl Origin {
    fn ending(&self) -> &'static str {
        match &self.source {
            Source::Riggy(release) => release.ending,
            Source::Makers(_) => ".zip",
        }
    }

    fn newest(&self) -> Result<Newest, String> {
        let release = match &self.source {
            Source::Riggy(release) => release,
            Source::Makers(newest) => return newest(),
        };
        let list = download::text(&format!("{}/{}.json", release.address, self.key))?;
        let unreadable = |_| "the list of versions cannot be read".to_owned();
        let signed: Signed = serde_json::from_str(&list).map_err(unreadable)?;
        let signer = bytes(release.signer.trim()).unwrap_or_default();
        let key = UnparsedPublicKey::new(&ED25519, &signer);
        let signature = bytes(&signed.signature).unwrap_or_default();
        key.verify(signed.pack.as_bytes(), &signature)
            .map_err(|_| "it is not signed by Riggy")?;
        let pack: Version = serde_json::from_str(&signed.pack).map_err(unreadable)?;
        if pack.program != self.key {
            return Err(format!("the list of versions is not for {}", self.name));
        }
        if pack.format != release.format {
            return Err("the newest version needs a newer Riggy".into());
        }
        let (version, ending) = (pack.version, release.ending);
        Ok(Newest {
            address: format!("{}/{}-{version}{ending}", release.address, self.key),
            version,
            size: pack.size,
            sha256: Some(pack.sha256),
        })
    }
}

impl OfSystem {
    fn new(program: PathBuf) -> Self {
        // In nixpkgs a folder is called like `…-searxng-0-unstable-2027-01-31`.
        let path = program.canonicalize().unwrap_or_else(|_| program.clone());
        let version = path.iter().rev().find_map(|name| {
            let name = name.to_str()?;
            let day = name.get(name.len().checked_sub(10)?..)?;
            let has_lines = day.match_indices('-').map(|(at, _)| at).eq([4, 7]);
            let day = day.replace('-', ".");
            (has_lines && is_version(&day)).then_some(day)
        });
        Self { program, version }
    }
}

/// Deletes all versions in `folder` that are older than the one in use.
fn tidy(folder: &Path, name: &str, present: Option<&str>) {
    for version in versions(folder) {
        if present.is_some_and(|present| numbers(&version) >= numbers(present)) {
            continue;
        }
        if let Err(err) = std::fs::remove_dir_all(folder.join(&version)) {
            eprintln!("riggy: cannot delete {name} {version}: {err}");
        }
    }
}

/// The newest version in `folder`.
fn newest(folder: &Path) -> Option<String> {
    versions(folder)
        .into_iter()
        .max_by_key(|version| numbers(version))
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

/// Whether it is a day such as "2027.01.31", which the time may follow as in "2027.01.31.235959", or a version such as "159.0.8154.112".
fn is_version(name: &str) -> bool {
    let is_number = |part: &str| {
        matches!(part.len(), 1..=9) && part.bytes().all(|letter| letter.is_ascii_digit())
    };
    matches!(name.split('.').count(), 3 | 4) && name.split('.').all(is_number)
}

/// What tells which of two versions is the later one.
fn numbers(version: &str) -> Vec<u32> {
    let parts = version.split('.');
    parts.map(|part| part.parse().unwrap_or(0)).collect()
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

    const FILE: &str = "program";
    const WORKS: &str = "works";
    const BROKEN: &str = "does not";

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
        tar.append_data(&mut header, FILE, program.as_bytes())
            .unwrap();
        let tar = tar.into_inner().unwrap();
        let packed = compress_to_vec(&tar[..], CompressionLevel::Fastest);
        let pack = serde_json::json!({ "program": "part", "format": 1, "version": version, "size": packed.len(), "sha256": hex(digest(&SHA256, &packed).as_ref()) }).to_string();
        let signature = hex(key.sign(pack.as_bytes()).as_ref());
        let list = serde_json::json!({ "pack": pack, "signature": signature }).to_string();
        let name = format!("part-{version}.tar.zst");
        vec![("part.json".into(), list.into()), (name, packed)]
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
        pack: Pack,
        files: Arc<Mutex<Files>>,
        root: PathBuf,
    }

    impl Scene {
        fn new(test: &str, runs: bool) -> Self {
            Self::with(test, runs, None)
        }

        /// `of_system` is the path of what the system has.
        fn with(test: &str, runs: bool, of_system: Option<&str>) -> Self {
            let root = std::env::temp_dir().join(format!("riggy-{test}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            let files = Arc::default();
            let origin = Origin {
                key: "part",
                name: "Part",
                source: Source::Riggy(Release {
                    address: server(&files),
                    format: 1,
                    ending: ".tar.zst",
                    signer: hex(key(1).public_key().as_ref()),
                }),
                is_needless: || false,
                trial: Arc::new(|folder| {
                    let text = std::fs::read_to_string(folder.join(FILE)).unwrap();
                    (text == WORKS)
                        .then_some(())
                        .ok_or_else(|| "it is broken".into())
                }),
                runs,
            };
            let mut pack = Pack::new(origin, of_system.map(PathBuf::from), root.join("parts"));
            pack.pause = Duration::from_millis(1);
            Self { pack, files, root }
        }

        /// How looking for a new version ends.
        fn updated(&self) -> (Option<String>, Update) {
            self.pack.start();
            let until = Instant::now() + Duration::from_secs(20);
            loop {
                let PackState { present, update } = self.pack.state();
                if !update.is_running() {
                    let version = match present {
                        Present::Fetched(version) => Some(version),
                        _ => None,
                    };
                    return (version, update);
                }
                assert!(Instant::now() < until, "{update:?}");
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
        let scene = Scene::new("pack", true);
        scene.pack.keep_new();
        // Riggy fetches nothing by itself that the user has not wanted once.
        assert_eq!(scene.pack.state(), PackState::default());
        assert_eq!(scene.pack.present(), None);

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
        let is_known = || scene.pack.state().update != Update::None;
        assert!(!is_known());
        scene.pack.keep_new();
        assert!(is_known());
        scene.updated();
        scene.pack.tidy();
        let mut left = names(&scene.pack.folder);
        left.sort();
        assert_eq!(left, ["2027.01.15", "asked"]);
        assert!(scene.pack.present().unwrap().join(FILE).exists());
    }

    #[test]
    fn the_newer_one_counts_of_the_systems_and_the_fetched() {
        let system = "/nix/store/abc-part-0-unstable-2027-01-10/bin/part";
        let scene = Scene::with("of-system", true, Some(system));
        assert_eq!(scene.pack.state().present, Present::OfSystem);

        scene.offer("2027.01.08", WORKS, 1);
        assert_eq!(scene.updated(), (None, Update::Newest));
        assert!(versions(&scene.pack.folder).is_empty());

        scene.offer("2027.01.15", WORKS, 1);
        assert_eq!(scene.updated().0.unwrap(), "2027.01.15");
        assert!(scene.pack.present().is_some());

        // The system was updated.
        let system = PathBuf::from(system.replace("01-10", "01-20"));
        let pack = Pack::new(
            scene.pack.origin.clone(),
            Some(system),
            scene.pack.folder.clone(),
        );
        assert_eq!(pack.state().present, Present::OfSystem);
        assert_eq!(pack.present(), None);
        pack.tidy();
        assert!(versions(&pack.folder).is_empty());

        // How old it is cannot be told, but the user wanted the other one.
        let scene = Scene::with("of-system-unknown", true, Some("/usr/bin/part"));
        scene.offer("2027.01.01", WORKS, 1);
        assert_eq!(scene.updated().0.unwrap(), "2027.01.01");
    }

    #[test]
    fn what_its_makers_offer_is_taken_whole_or_not_at_all() {
        let mut scene = Scene::new("makers", true);
        let Source::Riggy(release) = &scene.pack.origin.source else {
            panic!("it is a release");
        };
        let address = format!("{}/part.zip", release.address);
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        // So that its bytes can be found.
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored)
            .unix_permissions(0o755);
        zip.start_file(FILE, options).unwrap();
        zip.write_all(WORKS.as_bytes()).unwrap();
        let zip = zip.finish().unwrap().into_inner();
        let size = zip.len() as u64;
        let newest = move || {
            Ok(Newest {
                version: "159.0.8154.112".into(),
                address: address.clone(),
                size,
                sha256: None,
            })
        };
        scene.pack.origin.source = Source::Makers(Arc::new(newest));

        let mut damaged = zip.clone();
        let at = zip
            .windows(WORKS.len())
            .position(|it| it == WORKS.as_bytes());
        damaged[at.unwrap()] ^= 1;
        *scene.files.lock().unwrap() = vec![("part.zip".into(), damaged)];
        let (version, update) = scene.updated();
        assert_eq!(version, None);
        assert!(
            matches!(&update, Update::Failed(why) if why.contains("cannot unpack")),
            "{update:?}"
        );

        *scene.files.lock().unwrap() = vec![("part.zip".into(), zip)];
        assert_eq!(scene.updated().0.unwrap(), "159.0.8154.112");
        let program = scene.pack.present().unwrap().join(FILE);
        let mode = program.metadata().unwrap().permissions();
        assert_eq!(
            std::os::unix::fs::PermissionsExt::mode(&mode) & 0o777,
            0o755
        );

        // The user has installed one.
        scene.pack.origin.is_needless = || true;
        assert_eq!(scene.pack.state().present, Present::OfSystem);
        scene.pack.tidy();
        assert!(versions(&scene.pack.folder).is_empty());
    }

    #[test]
    fn nothing_is_taken_that_riggy_has_not_signed() {
        let scene = Scene::new("unsigned", true);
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
    fn what_does_not_run_goes_as_soon_as_a_newer_version_is_here() {
        let scene = Scene::new("replaced", false);
        for version in ["2027.01.01", "2027.01.01.083000", "2027.01.01.170000"] {
            scene.offer(version, WORKS, 1);
            assert_eq!(scene.updated().0.unwrap(), version);
        }
        let mut left = names(&scene.pack.folder);
        left.sort();
        assert_eq!(left, ["2027.01.01.170000", "asked"]);
    }

    #[test]
    fn a_version_consists_of_numbers() {
        for right in ["2027.01.31", "2027.01.31.235959", "159.0.8154.112"] {
            assert!(is_version(right));
        }
        assert!(numbers("2027.01.31.235959") > numbers("2027.01.31"));
        assert!(numbers("159.0.8154.112") > numbers("159.0.8154.99"));
        for wrong in ["../../../a", "1..2.3", "2027-01-31", "new", "2027.01"] {
            assert!(!is_version(wrong));
        }
    }

    #[test]
    fn the_keys_can_be_read() {
        let folder = PathBuf::new;
        for pack in [
            crate::search_engines::pack(None, folder(), folder()),
            crate::web_pages::pack(folder()),
        ] {
            let Source::Riggy(release) = pack.origin.source else {
                panic!("{} is from its makers", pack.origin.name);
            };
            assert_eq!(bytes(release.signer.trim()).unwrap().len(), 32);
        }
    }
}
