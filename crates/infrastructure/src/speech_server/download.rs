//! Downloads the voice model. A download that was cut off goes on where it ended, and only files that arrived unharmed get their names.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use aws_lc_rs::digest::{Context, SHA256};
use riggy_domain::ports::VoiceDownload;
use riggy_domain::settings::{SpeechSettings, VoiceModel};
use riggy_domain::speech::VoiceFiles;
use ureq::http::StatusCode;

use super::model::{ModelFile, SOURCE, model_files, model_folder};

/// How long the other side may stay silent.
const SILENCE: Duration = Duration::from_secs(20);
/// How often in a row it may fail without a single new byte.
const ATTEMPTS: u32 = 5;

pub struct QwenDownload {
    own_folder: PathBuf,
    source: Source,
    /// The one that runs or has ended last.
    job: Mutex<Option<Arc<Job>>>,
    /// Held by the job at work, so that a stopped one has let go of the files before the next one takes them.
    at_work: Arc<Mutex<()>>,
}

#[derive(Clone, Copy)]
struct Source {
    address: &'static str,
    files: fn(VoiceModel) -> [ModelFile; 2],
    /// How long to wait after a fault.
    pause: Duration,
}

struct Job {
    model: VoiceModel,
    folder: PathBuf,
    here: AtomicU64,
    is_stopped: AtomicBool,
    fault: Mutex<Option<String>>,
}

/// Why a file has not arrived.
enum Fault {
    /// It may work the next time.
    Network(String),
    Final(String),
}

impl QwenDownload {
    /// `own_folder` is where the files go unless the user names another folder.
    pub fn new(own_folder: PathBuf) -> Self {
        let source = Source {
            address: SOURCE,
            files: model_files,
            pause: Duration::from_secs(3),
        };
        Self::from(source, own_folder)
    }

    fn from(source: Source, own_folder: PathBuf) -> Self {
        Self {
            own_folder,
            source,
            job: Mutex::default(),
            at_work: Arc::default(),
        }
    }
}

impl VoiceDownload for QwenDownload {
    fn files(&self, settings: &SpeechSettings) -> VoiceFiles {
        let folder = model_folder(settings, &self.own_folder);
        let files = (self.source.files)(settings.model);
        if files.iter().all(|file| folder.join(file.name).exists()) {
            return VoiceFiles::Present;
        }
        let whole = files.iter().map(|file| file.size).sum();
        let job = self.job.lock().unwrap();
        if let Some(job) = job.as_ref().filter(|job| job.is_for(settings, &folder)) {
            if let Some(reason) = &*job.fault.lock().unwrap() {
                return VoiceFiles::Failed(reason.clone());
            }
            if !job.is_stopped() {
                let here = job.here.load(Ordering::Relaxed);
                return VoiceFiles::Coming { here, whole };
            }
        }
        VoiceFiles::Missing(whole - files.iter().map(|file| file.present(&folder)).sum::<u64>())
    }

    fn start(&self, settings: &SpeechSettings) {
        let folder = model_folder(settings, &self.own_folder);
        let mut present = self.job.lock().unwrap();
        if let Some(job) = &*present {
            let is_over = job.is_stopped() || job.fault.lock().unwrap().is_some();
            if job.is_for(settings, &folder) && !is_over {
                return;
            }
            job.stop();
        }
        let files = (self.source.files)(settings.model);
        let job = Arc::new(Job {
            model: settings.model,
            here: AtomicU64::new(files.iter().map(|file| file.present(&folder)).sum()),
            folder,
            is_stopped: AtomicBool::new(false),
            fault: Mutex::default(),
        });
        *present = Some(job.clone());
        let (source, at_work) = (self.source, self.at_work.clone());
        std::thread::spawn(move || {
            let _alone = at_work.lock();
            if let Err(reason) = job.run(source) {
                eprintln!("riggy: download of the voice model: {reason}");
                *job.fault.lock().unwrap() = Some(reason);
            }
        });
    }

    fn stop(&self) {
        if let Some(job) = &*self.job.lock().unwrap() {
            job.stop();
        }
    }
}

impl ModelFile {
    /// Its name while it is not complete.
    fn part(&self, folder: &Path) -> PathBuf {
        folder.join(format!("{}.part", self.name))
    }

    /// How many bytes of it are here.
    fn present(&self, folder: &Path) -> u64 {
        if folder.join(self.name).exists() {
            return self.size;
        }
        length(&self.part(folder)).min(self.size)
    }
}

impl Job {
    fn is_for(&self, settings: &SpeechSettings, folder: &Path) -> bool {
        self.model == settings.model && self.folder == folder
    }

    fn is_stopped(&self) -> bool {
        self.is_stopped.load(Ordering::Relaxed)
    }

    fn stop(&self) {
        self.is_stopped.store(true, Ordering::Relaxed);
    }

    /// Gets every file that is missing. Ends early when it is stopped.
    fn run(&self, source: Source) -> Result<(), String> {
        let folder = self.folder.display();
        std::fs::create_dir_all(&self.folder)
            .map_err(|err| format!("cannot create {folder}: {err}"))?;
        let files = (source.files)(self.model);
        let here: u64 = files.iter().map(|file| file.present(&self.folder)).sum();
        let missing = files.iter().map(|file| file.size).sum::<u64>() - here;
        let space = rustix::fs::statvfs(&self.folder)
            .map_err(|err| format!("cannot look at {folder}: {err}"))?;
        if space.f_bavail.saturating_mul(space.f_frsize) < missing {
            return Err(format!("there is not enough space in {folder}"));
        }
        for file in &files {
            let is_here = self.folder.join(file.name).exists();
            if !is_here && !self.is_stopped() {
                self.fetch(source, file)?;
            }
        }
        Ok(())
    }

    fn fetch(&self, source: Source, file: &ModelFile) -> Result<(), String> {
        let part = file.part(&self.folder);
        let mut failures = 0;
        while length(&part) != file.size {
            let before = length(&part);
            match self.receive(source.address, file, &part) {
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
                    std::thread::sleep(source.pause);
                }
            }
            if self.is_stopped() {
                return Ok(());
            }
        }
        let fault = |err: io::Error| format!("cannot keep {}: {err}", file.name);
        if digest(&part).map_err(fault)? != file.sha256 {
            // Going on with it would never help.
            std::fs::remove_file(&part).map_err(fault)?;
            return Err(format!("{} arrived damaged", file.name));
        }
        std::fs::rename(&part, self.folder.join(file.name)).map_err(fault)
    }

    /// Adds what is missing to `part`, until it is complete, something fails or the job is stopped.
    fn receive(&self, address: &str, file: &ModelFile, part: &Path) -> Result<(), Fault> {
        let disk = |err: io::Error| Fault::Final(format!("cannot write {}: {err}", part.display()));
        let network = |reason: String| Fault::Network(format!("the connection failed: {reason}"));
        let mut here = length(part);
        if here > file.size {
            std::fs::remove_file(part).map_err(disk)?;
            here = 0;
        }
        let answer = agent()
            .get(format!("{address}/{}", file.name))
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

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    use super::*;
    use crate::speech_server::fake::waited_for;

    /// Every file of the test consists of so many zeros.
    const SIZE: usize = 300_000;
    /// The server hangs up after so many bytes.
    const CUT: usize = 130_000;
    const ZEROS: &str = "886715e4051e827f4fe215df3053af3f85ad0d352db2c829c7487af6d78efe30";

    fn good_files(_: VoiceModel) -> [ModelFile; 2] {
        ["talker", "codec"].map(|name| ModelFile {
            name,
            size: SIZE as u64,
            sha256: ZEROS,
        })
    }

    fn damaged_files(model: VoiceModel) -> [ModelFile; 2] {
        good_files(model).map(|file| ModelFile {
            sha256: "0",
            ..file
        })
    }

    /// The address of a server that knows ranges, and what it was asked for.
    fn server() -> (&'static str, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let kept = asked.clone();
        std::thread::spawn(move || {
            for mut client in listener.incoming().flatten() {
                let request = BufReader::new(client.try_clone().unwrap());
                let lines: Vec<String> = request
                    .lines()
                    .map_while(Result::ok)
                    .take_while(|line| !line.is_empty())
                    .collect();
                let range = lines
                    .iter()
                    .find_map(|line| {
                        line.to_lowercase()
                            .strip_prefix("range: ")
                            .map(String::from)
                    })
                    .unwrap();
                let from: usize = range
                    .trim_start_matches("bytes=")
                    .trim_end_matches('-')
                    .parse()
                    .unwrap();
                kept.lock().unwrap().push(format!("{} {from}", lines[0]));
                let rest = SIZE - from;
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Length: {rest}\r\nConnection: close\r\n\r\n"
                );
                let _ = client.write_all(head.as_bytes());
                let _ = client.write_all(&vec![0; rest.min(CUT)]);
            }
        });
        (address.leak(), asked)
    }

    fn download(
        test: &str,
        address: &'static str,
        files: fn(VoiceModel) -> [ModelFile; 2],
    ) -> QwenDownload {
        let folder = std::env::temp_dir().join(format!("riggy-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let source = Source {
            address,
            files,
            pause: Duration::from_millis(1),
        };
        QwenDownload::from(source, folder)
    }

    /// How a download that was started ends.
    fn end(download: &QwenDownload, settings: &SpeechSettings) -> VoiceFiles {
        let is_over = || {
            let files = download.files(settings);
            (!matches!(files, VoiceFiles::Coming { .. })).then_some(files)
        };
        waited_for(is_over, None).unwrap()
    }

    #[test]
    fn a_download_that_is_cut_off_goes_on_where_it_ended() {
        let (address, asked) = server();
        let download = download("download", address, good_files);
        let settings = SpeechSettings::default();
        let folder = download.own_folder.clone();
        assert_eq!(download.files(&settings), VoiceFiles::Missing(600_000));
        // Left over from an earlier day.
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("talker.part"), vec![0; 100_000]).unwrap();
        assert_eq!(download.files(&settings), VoiceFiles::Missing(500_000));

        download.start(&settings);
        assert_eq!(end(&download, &settings), VoiceFiles::Present);
        assert_eq!(length(&folder.join("codec")), SIZE as u64);
        let asked = asked.lock().unwrap();
        assert_eq!(asked[0], "GET /talker HTTP/1.1 100000");
        // A hang-up may lose the last bytes, but never what was kept.
        assert!(asked.len() >= 5);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_damaged_file_gets_no_name() {
        let (address, _) = server();
        let download = download("damaged", address, damaged_files);
        let settings = SpeechSettings::default();
        download.start(&settings);
        let failed = VoiceFiles::Failed("talker arrived damaged".into());
        assert_eq!(end(&download, &settings), failed);
        assert!(!download.own_folder.join("talker.part").exists());
        // Another model has not failed.
        let other = SpeechSettings {
            model: VoiceModel::Small,
            ..settings
        };
        assert_eq!(download.files(&other), VoiceFiles::Missing(600_000));
        std::fs::remove_dir_all(&download.own_folder).unwrap();
    }

    #[test]
    fn without_a_connection_it_gives_up() {
        let download = download("offline", "http://127.0.0.1:1", good_files);
        let settings = SpeechSettings::default();
        download.start(&settings);
        assert!(matches!(end(&download, &settings), VoiceFiles::Failed(_)));
        download.stop();
        std::fs::remove_dir_all(&download.own_folder).unwrap();
    }
}
