//! Windows-only, manually triggered update UI. No periodic network access.
//! Reuses the verified release/manifest service; TLS runs off the GUI thread.
use eframe::egui;
use iris_live_stt_infrastructure::github_http;
use iris_live_stt_windows_installer::{
    InstalledIdentity, load,
    release_feed::WindowsCandidate,
    release_service::{ReleaseTransport, WindowsUpdateService},
};
use std::{
    ffi::OsString,
    fs::{File, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    thread,
};
use tempfile::TempDir;

const RELEASES: &str = "https://github.com/KobaProduction/IrisLiveSTT/releases";
const DOWNLOAD_PREFIX: &str = "IrisLiveUpdate-";
// Windows FILE_SHARE_READ: allow execution, prohibit replacement after verification.
const FILE_SHARE_READ: u32 = 1;

#[derive(Clone, Copy)]
struct GithubTransport;

impl ReleaseTransport for GithubTransport {
    fn get(&self, url: &str, max_bytes: usize) -> Result<Option<Vec<u8>>, String> {
        github_http::get_bytes(url, max_bytes)
    }

    fn download(&self, candidate: &WindowsCandidate, path: &Path) -> Result<(), String> {
        github_http::download_verified(
            &candidate.download_url,
            path,
            candidate.size,
            &candidate.sha256,
        )
    }
}

struct StagedSetup {
    candidate: WindowsCandidate,
    directory: TempDir,
    locked: File,
}

impl StagedSetup {
    fn path(&self) -> PathBuf {
        self.directory.path().join(&self.candidate.name)
    }

    fn verify(&self) -> Result<(), String> {
        // Keep the file open with FILE_SHARE_READ until ShellExecute accepts it.
        self.locked.metadata().map_err(|error| error.to_string())?;
        self.candidate.verify_download(&self.path())
    }
}

enum UpdateState {
    Idle,
    Checking,
    Current,
    Available(WindowsCandidate),
    Downloading,
    Ready(StagedSetup),
    Launching(StagedSetup),
    Started,
    Failed(String),
}

enum Event {
    Checked(Result<Option<WindowsCandidate>, String>),
    Downloaded(Result<StagedSetup, String>),
    Launched(Result<(), String>),
}

pub struct WindowsUpdater {
    identity_file: PathBuf,
    status: UpdateState,
    sender: Sender<Event>,
    events: Receiver<Event>,
    context: egui::Context,
}

impl WindowsUpdater {
    pub fn new(program_dir: &Path, context: egui::Context) -> Self {
        let (sender, events) = mpsc::channel();
        Self {
            identity_file: program_dir.join(iris_live_stt_windows_installer::META),
            status: UpdateState::Idle,
            sender,
            events,
            context,
        }
    }

    pub fn poll(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Checked(Ok(Some(candidate))) => {
                    self.status = UpdateState::Available(candidate);
                }
                Event::Checked(Ok(None)) => self.status = UpdateState::Current,
                Event::Checked(Err(error)) | Event::Downloaded(Err(error)) => {
                    self.status = UpdateState::Failed(error);
                }
                Event::Downloaded(Ok(staged)) => self.status = UpdateState::Ready(staged),
                Event::Launched(result) => {
                    if let UpdateState::Launching(staged) =
                        std::mem::replace(&mut self.status, UpdateState::Idle)
                    {
                        self.status = match result {
                            Ok(()) => {
                                // NSIS keeps running after the original Iris process exits.
                                // Retain the verified setup until Windows finishes installation.
                                let _ = staged.directory.keep();
                                UpdateState::Started
                            }
                            Err(error) => UpdateState::Failed(error),
                        };
                    }
                }
            }
        }
    }

    fn spawn(&mut self, job: impl FnOnce() -> Event + Send + 'static) {
        let sender = self.sender.clone();
        let context = self.context.clone();
        if let Err(error) = thread::Builder::new()
            .name("iris-live-update".into())
            .spawn(move || {
                let _ = sender.send(job());
                context.request_repaint();
            })
        {
            self.status = UpdateState::Failed(format!("Could not start update worker: {error}"));
        }
    }

    fn check(&mut self) {
        if matches!(
            self.status,
            UpdateState::Checking | UpdateState::Downloading | UpdateState::Launching(_)
        ) {
            return;
        }
        let source = self.identity_file.clone();
        self.status = UpdateState::Checking;
        self.spawn(move || {
            let result = (|| {
                let installed: InstalledIdentity = load(&source)?;
                installed.validate()?;
                WindowsUpdateService::new(GithubTransport).check(&installed)
            })();
            Event::Checked(result)
        });
    }

    fn download(&mut self) {
        let UpdateState::Available(candidate) = &self.status else {
            return;
        };
        let candidate = candidate.clone();
        self.status = UpdateState::Downloading;
        self.spawn(move || Event::Downloaded(stage(candidate)));
    }

    fn install(&mut self) {
        let UpdateState::Ready(staged) = std::mem::replace(&mut self.status, UpdateState::Idle)
        else {
            return;
        };
        if let Err(error) = staged.verify() {
            self.status = UpdateState::Failed(error);
            return;
        }
        let path = staged.path();
        self.status = UpdateState::Launching(staged);
        self.spawn(move || {
            let flags = [
                OsString::from("/S"),
                OsString::from("/UPDATE"),
                OsString::from("/RESTART"),
            ];
            let result = win_desktop_utils::run_as_admin(path.as_os_str(), &flags)
                .map_err(|error| format!("Windows UAC/setup launch: {error}"));
            Event::Launched(result)
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui) {
        self.poll();
        if let Ok(identity) = load::<InstalledIdentity>(&self.identity_file) {
            ui.label(format!("{} · {}", identity.channel, identity.version));
        } else {
            ui.weak("Проверка обновлений доступна после установки Iris Live.");
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Проверить обновления").clicked() {
                self.check();
            }
            if ui.button("Открыть выпуски GitHub").clicked()
                && let Err(error) = win_desktop_utils::open_url(RELEASES)
            {
                self.status = UpdateState::Failed(format!("Не удалось открыть браузер: {error}"));
            }
        });
        match &self.status {
            UpdateState::Idle => {}
            UpdateState::Checking => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Проверка GitHub Releases…");
                });
            }
            UpdateState::Current => {
                ui.label("Установлена актуальная версия.");
            }
            UpdateState::Available(candidate) => {
                let version = candidate.version.clone();
                ui.label(format!("Доступна версия {version}"));
                if ui.button("Скачать и проверить").clicked() {
                    self.download();
                }
            }
            UpdateState::Downloading => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Загрузка и проверка установщика…");
                });
            }
            UpdateState::Ready(staged) => {
                ui.label(format!(
                    "Установщик {} проверен (SHA-256).",
                    staged.candidate.version
                ));
                if ui.button("Установить обновление").clicked() {
                    self.install();
                }
            }
            UpdateState::Launching(_) => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label("Ожидание подтверждения UAC…");
                });
            }
            UpdateState::Started => {
                ui.label("Обновление запущено. Iris Live закроется и затем снова появится в трее.");
            }
            UpdateState::Failed(error) => {
                ui.colored_label(egui::Color32::from_rgb(240, 110, 110), error);
            }
        }
    }
}

fn stage(candidate: WindowsCandidate) -> Result<StagedSetup, String> {
    let directory = tempfile::Builder::new()
        .prefix(DOWNLOAD_PREFIX)
        .tempdir()
        .map_err(|error| error.to_string())?;
    let path = directory.path().join(&candidate.name);
    WindowsUpdateService::new(GithubTransport).download(&candidate, &path)?;
    let locked = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&path)
        .map_err(|error| error.to_string())?;
    let prepared = StagedSetup {
        candidate,
        directory,
        locked,
    };
    prepared.verify()?;
    Ok(prepared)
}
