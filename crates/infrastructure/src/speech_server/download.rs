//! Downloads the voice model.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use riggy_domain::ports::VoiceDownload;
use riggy_domain::settings::{SpeechSettings, VoiceModel};
use riggy_domain::speech::VoiceFiles;

use super::model::{SOURCE, model_files, model_folder};
use crate::download::{RemoteFile, Transfer, make_room};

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
    files: fn(VoiceModel) -> [RemoteFile<'static>; 2],
    /// How long to wait after a fault.
    pause: Duration,
}

struct Job {
    model: VoiceModel,
    folder: PathBuf,
    transfer: Transfer,
    fault: Mutex<Option<String>>,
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
            if !job.transfer.is_stopped() {
                let here = job.transfer.here();
                return VoiceFiles::Coming { here, whole };
            }
        }
        VoiceFiles::Missing(whole - files.iter().map(|file| file.present(&folder)).sum::<u64>())
    }

    fn start(&self, settings: &SpeechSettings) {
        let folder = model_folder(settings, &self.own_folder);
        let mut present = self.job.lock().unwrap();
        if let Some(job) = &*present {
            let is_over = job.transfer.is_stopped() || job.fault.lock().unwrap().is_some();
            if job.is_for(settings, &folder) && !is_over {
                return;
            }
            job.transfer.stop();
        }
        let source = self.source;
        let files = (source.files)(settings.model);
        let job = Arc::new(Job {
            model: settings.model,
            transfer: Transfer::new(
                files.iter().map(|file| file.present(&folder)).sum(),
                source.pause,
            ),
            folder,
            fault: Mutex::default(),
        });
        *present = Some(job.clone());
        let at_work = self.at_work.clone();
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
            job.transfer.stop();
        }
    }
}

impl Job {
    fn is_for(&self, settings: &SpeechSettings, folder: &Path) -> bool {
        self.model == settings.model && self.folder == folder
    }

    /// Gets every file that is missing. Ends early when it is stopped.
    fn run(&self, source: Source) -> Result<(), String> {
        let files = (source.files)(self.model);
        let here: u64 = files.iter().map(|file| file.present(&self.folder)).sum();
        make_room(
            &self.folder,
            files.iter().map(|file| file.size).sum::<u64>() - here,
        )?;
        for file in &files {
            let is_here = self.folder.join(file.name).exists();
            if !is_here && !self.transfer.is_stopped() {
                let address = format!("{}/{}", source.address, file.name);
                self.transfer.fetch(&address, file, &self.folder)?;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::*;
    use crate::speech_server::fake::waited_for;

    /// Every file of the test consists of so many zeros.
    const SIZE: usize = 300_000;
    /// The server hangs up after so many bytes.
    const CUT: usize = 130_000;
    const ZEROS: &str = "886715e4051e827f4fe215df3053af3f85ad0d352db2c829c7487af6d78efe30";

    fn good_files(_: VoiceModel) -> [RemoteFile<'static>; 2] {
        ["talker", "codec"].map(|name| RemoteFile {
            name,
            size: SIZE as u64,
            sha256: Some(ZEROS),
        })
    }

    fn damaged_files(model: VoiceModel) -> [RemoteFile<'static>; 2] {
        good_files(model).map(|file| RemoteFile {
            sha256: Some("0"),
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
        files: fn(VoiceModel) -> [RemoteFile<'static>; 2],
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
        assert_eq!(folder.join("codec").metadata().unwrap().len(), SIZE as u64);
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
