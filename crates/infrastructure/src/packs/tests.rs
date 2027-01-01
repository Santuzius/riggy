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
