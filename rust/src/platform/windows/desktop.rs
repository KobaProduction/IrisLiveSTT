//! Blazer-style eframe shell: one Rust core, one egui view, Windows WASAPI.
use crate::{
    audio::MicStream,
    desktop_chrome::DesktopChrome,
    dictation_panel,
    hotkey::HotkeyListener,
    input_writer::{Command as EditorCommand, Event as EditorEvent, InputWriter},
    tray::{Action as TrayAction, Tray},
    updates::WindowsUpdater,
    voice_metrics::VoiceTelemetry,
};
use eframe::egui;
use iris_live_stt_application::{Intent, SpeechApplication};
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_client_ui::SpeechView;
use iris_live_stt_domain::{Owner, Phase};
use iris_live_stt_infrastructure::{ModelDirectory, NativeRecognizer, RedbSettingsStore};
use iris_live_stt_presentation::Controller;
use iris_live_stt_windows_installer::{InstalledIdentity, META, load};
use std::{
    collections::VecDeque,
    env,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

pub fn run(background: bool) -> Result<(), Box<dyn std::error::Error>> {
    let data = app_data_dir()?;
    let executable = env::current_exe()?;
    let program_dir = executable
        .parent()
        .ok_or("Windows executable directory is missing")?;
    let close_signal = program_dir.join(".iris-maintenance-close");
    let bundled = program_dir.join("models");
    let models = ModelDirectory::new(data.join("models")).with_fallback(bundled);
    let decoder = NativeRecognizer::new(models.clone()).map_err(|error| error.detail)?;
    let store =
        RedbSettingsStore::open(&data.join("settings.redb")).map_err(|error| error.detail)?;
    let application =
        SpeechApplication::new(Box::new(decoder), Box::new(store)).map_err(|error| error.detail)?;
    let client = ClientHandle::spawn(application)?;
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_app_id("iris-live")
            .with_inner_size([850.0, 670.0])
            .with_min_inner_size([360.0, 420.0])
            .with_visible(!background),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    eframe::run_native(
        "Iris Live",
        options,
        Box::new(move |creation| {
            let ctx = creation.egui_ctx.clone();
            let notifier = Arc::new(move || ctx.request_repaint());
            let controller = Controller::new(Box::new(client.clone()), notifier)
                .map_err(|error| format!("Failed to attach to speech core: {error:?}"))?;
            Ok(Box::new(DesktopApp::new(
                SpeechView::new(&creation.egui_ctx, controller),
                client,
                creation.egui_ctx.clone(),
                models,
                close_signal,
                program_dir.to_path_buf(),
            )?))
        }),
    )?;
    Ok(())
}

fn app_data_dir() -> Result<PathBuf, Box<dyn std::error::Error>> {
    let root = env::var_os("LOCALAPPDATA").ok_or("Windows LOCALAPPDATA is not configured")?;
    let binary = env::current_exe()?;
    let directory = binary
        .parent()
        .ok_or("Windows executable directory is missing")?;
    let identity_file = directory.join(META);
    let channel = if identity_file.exists() {
        let identity: InstalledIdentity = load(&identity_file)?;
        identity.validate()?;
        Some(identity.channel)
    } else {
        None
    };
    Ok(PathBuf::from(root)
        .join("Koba Production")
        .join(data_subdir(channel.as_deref())))
}

fn data_subdir(channel: Option<&str>) -> &'static str {
    if channel == Some("nightly") {
        "Iris Live Nightly"
    } else {
        "Iris Live"
    }
}

struct DesktopApp {
    view: SpeechView,
    client: ClientHandle,
    capture: Option<MicStream>,
    generation: Arc<AtomicU64>,
    errors: Receiver<String>,
    errors_tx: mpsc::Sender<String>,
    repaint: egui::Context,
    had_focus: bool,
    microphone_name: String,
    microphone_level: Arc<AtomicU32>,
    dropped_chunks: Arc<AtomicU64>,
    voice_metrics: VoiceTelemetry,
    model_dir: ModelDirectory,
    import_notice: Option<String>,
    microphones: Vec<String>,
    hotkey: Option<HotkeyListener>,
    hotkey_error: Option<String>,
    input: InputWriter,
    input_ready: bool,
    pending_capture: bool,
    needs_retarget: bool,
    retry_after: Option<Instant>,
    last_sent_text: Option<u64>,
    last_delivered_text: Option<u64>,
    voice_palette: bool,
    pending_start: bool,
    pending_stop: bool,
    stop_after_start: bool,
    palette_tx: Sender<dictation_panel::Action>,
    palette_rx: Receiver<dictation_panel::Action>,
    waveform: VecDeque<f32>,
    tray: Tray,
    exit_requested: bool,
    close_signal: PathBuf,
    updater: WindowsUpdater,
}

impl DesktopApp {
    fn new(
        view: SpeechView,
        client: ClientHandle,
        repaint: egui::Context,
        model_dir: ModelDirectory,
        close_signal: PathBuf,
        program_dir: PathBuf,
    ) -> Result<Self, String> {
        let tray = Tray::new(&repaint).map_err(|error| error.to_string())?;
        let (errors_tx, errors) = mpsc::channel();
        let (palette_tx, palette_rx) = mpsc::channel();
        let hotkey = HotkeyListener::register(repaint.clone());
        let (hotkey, hotkey_error) = match hotkey {
            Ok(listener) => (Some(listener), None),
            Err(problem) => (None, Some(problem)),
        };
        let input = InputWriter::spawn(repaint.clone())?;
        let updater = WindowsUpdater::new(&program_dir, repaint.clone());
        Ok(Self {
            view,
            client,
            capture: None,
            generation: Arc::new(AtomicU64::new(0)),
            errors,
            errors_tx,
            repaint,
            had_focus: true,
            microphone_name: MicStream::default_device_name()
                .unwrap_or_else(|problem| format!("Unavailable ({problem})")),
            microphone_level: Arc::new(AtomicU32::new(0)),
            dropped_chunks: Arc::new(AtomicU64::new(0)),
            voice_metrics: VoiceTelemetry::default(),
            model_dir,
            import_notice: None,
            microphones: MicStream::device_names().unwrap_or_default(),
            hotkey,
            hotkey_error,
            input,
            input_ready: false,
            pending_capture: false,
            needs_retarget: false,
            retry_after: None,
            last_sent_text: None,
            last_delivered_text: None,
            voice_palette: false,
            pending_start: false,
            pending_stop: false,
            stop_after_start: false,
            palette_tx,
            palette_rx,
            waveform: VecDeque::from(vec![0.0; 40]),
            tray,
            exit_requested: false,
            close_signal,
            updater,
        })
    }

    fn process_tray(&mut self, ctx: &egui::Context) {
        let actions = self.tray.pending();
        for action in actions {
            match action {
                TrayAction::Open => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                TrayAction::Exit => {
                    self.exit_requested = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }
    }

    fn check_maintenance_shutdown(&mut self, ctx: &egui::Context) {
        if std::fs::read_to_string(&self.close_signal)
            .is_ok_and(|value| value == "IrisLive.Close.v1")
        {
            self.exit_requested = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn keep_resident(&mut self, ctx: &egui::Context) {
        if ctx.input(|input| input.viewport().close_requested()) && !self.exit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            // Hiding the UI cannot leave an Activity-owned microphone running.
            let _ = self.client.send(Intent::Backgrounded(Owner::ActivityLive));
        }
    }

    fn tick(&mut self, ctx: &egui::Context) {
        self.process_tray(ctx);
        self.check_maintenance_shutdown(ctx);
        self.keep_resident(ctx);
        if self.exit_requested {
            return;
        }
        self.poll_hotkey();
        self.poll_editor();
        self.process_palette_actions();
        self.update_capture();
        self.updater.poll();
        self.sync_editor();
        self.reconcile_voice_session();
        self.update_waveform();
        // Viewports must be created during App::ui, never during App::logic.
        // Installer requests are stored in the protected installation
        // directory, including while the main window is hidden in the tray.
        ctx.request_repaint_after(std::time::Duration::from_millis(if self.voice_palette {
            33
        } else if self.capture.is_some() {
            80
        } else {
            250
        }));
        if self.voice_palette {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
    }

    fn show_palette(&mut self, ctx: &egui::Context) {
        if let (true, Some(snapshot)) = (self.voice_palette, self.client.snapshot()) {
            let metrics = self.voice_metrics.sample(
                snapshot.transcript.committed(),
                self.dropped_chunks.load(Ordering::Relaxed),
            );
            dictation_panel::show(
                ctx,
                &snapshot,
                self.waveform.make_contiguous(),
                metrics,
                self.hotkey_error.as_deref(),
                &self.palette_tx,
            );
        }
    }

    fn update_waveform(&mut self) {
        if !self.voice_palette {
            return;
        }
        let active = self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard));
        let level = if active {
            f32::from_bits(self.microphone_level.load(Ordering::Acquire))
        } else {
            0.0
        };
        let _ = self.waveform.pop_front();
        self.waveform.push_back(level);
    }

    fn reconcile_voice_session(&mut self) {
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        self.voice_metrics.observe(snapshot.phase);
        if self.pending_start && snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard) {
            self.pending_start = false;
            if self.stop_after_start {
                self.stop_after_start = false;
                self.pending_stop = self.client.send(Intent::Stop(Owner::VoiceKeyboard)).is_ok();
            } else if self.needs_retarget {
                let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
            }
        }
        if self.pending_start && snapshot.phase == Phase::Idle && snapshot.last_error.is_some() {
            self.pending_start = false;
            self.stop_after_start = false;
            self.hotkey_error = snapshot.last_error;
            self.voice_palette = false;
            self.clear_editor();
        }
        if self.pending_stop
            && snapshot.phase == Phase::Idle
            && (!self.input_ready
                || self.last_delivered_text == Some(snapshot.transcript.revision()))
        {
            self.pending_stop = false;
            self.stop_after_start = false;
            self.voice_palette = false;
            self.clear_editor();
            self.hotkey_error = None;
        }
    }

    fn process_palette_actions(&mut self) {
        let commands: Vec<_> = self.palette_rx.try_iter().collect();
        for action in commands {
            self.handle_palette_action(action);
        }
    }

    fn handle_palette_action(&mut self, action: dictation_panel::Action) {
        let phase = self.client.snapshot().map(|state| state.phase);
        match (action, phase) {
            (dictation_panel::Action::Pause, Some(Phase::Capturing(Owner::VoiceKeyboard))) => {
                let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
            }
            (dictation_panel::Action::Resume, Some(Phase::Paused(Owner::VoiceKeyboard))) => {
                if self.needs_retarget {
                    self.retry_capture();
                } else {
                    let _ = self.client.send(Intent::Resume(Owner::VoiceKeyboard));
                }
            }
            (
                dictation_panel::Action::Stop,
                Some(Phase::Capturing(Owner::VoiceKeyboard) | Phase::Paused(Owner::VoiceKeyboard)),
            ) => {
                self.pending_stop = self.client.send(Intent::Stop(Owner::VoiceKeyboard)).is_ok();
            }
            (dictation_panel::Action::Stop, Some(Phase::Idle)) if self.pending_start => {
                self.stop_after_start = true;
            }
            (dictation_panel::Action::Stop, Some(Phase::Idle)) => {
                self.voice_palette = false;
                self.clear_editor();
                self.hotkey_error = None;
            }
            _ => {}
        }
    }

    fn update_capture(&mut self) {
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        self.generation
            .store(snapshot.transcript.generation(), Ordering::Release);
        let active = matches!(
            snapshot.phase,
            Phase::Capturing(Owner::ActivityLive | Owner::VoiceKeyboard)
        );
        match (active, self.capture.is_some()) {
            (true, false) => self.start_capture(),
            (false, true) => {
                self.capture = None;
                self.microphone_level.store(0, Ordering::Release);
            }
            _ => {}
        }
        while let Ok(error) = self.errors.try_recv() {
            self.capture = None;
            self.microphone_level.store(0, Ordering::Release);
            let _ = self.client.send(Intent::CaptureFailed(error));
        }
    }

    fn start_capture(&mut self) {
        let context = self.repaint.clone();
        let wake = Arc::new(move || context.request_repaint());
        let selected = self
            .client
            .snapshot()
            .and_then(|state| state.settings.microphone_device);
        match MicStream::open(
            self.client.clone(),
            self.generation.clone(),
            self.errors_tx.clone(),
            wake,
            self.microphone_level.clone(),
            self.dropped_chunks.clone(),
            selected.as_deref(),
        ) {
            Ok(mic) => self.capture = Some(mic),
            Err(problem) => {
                let _ = self.client.send(Intent::CaptureFailed(problem));
            }
        }
    }

    fn poll_hotkey(&mut self) {
        let events: Vec<_> = self
            .hotkey
            .as_ref()
            .map(|listener| listener.events.try_iter().collect())
            .unwrap_or_default();
        for () in events {
            if self.pending_start || self.pending_capture || self.pending_stop {
                continue;
            }
            let Some(snapshot) = self.client.snapshot() else {
                continue;
            };
            match snapshot.phase {
                Phase::Idle if snapshot.selected_model.is_some() => self.retry_capture(),
                Phase::Capturing(Owner::VoiceKeyboard) => {
                    let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
                }
                Phase::Paused(Owner::VoiceKeyboard) => {
                    if self.needs_retarget {
                        self.retry_capture();
                    } else {
                        let _ = self.client.send(Intent::Resume(Owner::VoiceKeyboard));
                    }
                }
                // Outside text fields and during unrelated recording there
                // is no modal error or phantom voice OSD.
                _ => {}
            }
        }
    }

    fn poll_editor(&mut self) {
        let events: Vec<_> = self.input.events.try_iter().collect();
        for event in events {
            match event {
                EditorEvent::Acquired if self.pending_capture => self.start_external_session(),
                EditorEvent::Acquired => self.input.release(),
                EditorEvent::Ignored => self.pending_capture = false,
                EditorEvent::Delivered { revision, latency } => {
                    self.last_delivered_text = Some(revision);
                    self.retry_after = None;
                    self.voice_metrics.delivered(latency);
                }
                EditorEvent::Retry(_) => {
                    // A verification failure before injection can be retried
                    // with the latest snapshot; never replay an unknown send.
                    self.voice_metrics.warning();
                    self.last_sent_text = None;
                    self.retry_after = Some(Instant::now() + Duration::from_millis(120));
                }
                EditorEvent::Failed(problem) => self.pause_for_editor_error(problem),
            }
        }
    }

    fn retry_capture(&mut self) {
        if self.pending_capture || self.pending_start || self.pending_stop {
            return;
        }
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        let request = EditorCommand::Acquire {
            committed: snapshot.transcript.committed().to_owned(),
            generation: snapshot.transcript.generation(),
        };
        match self.input.offer(request) {
            Ok(true) => self.pending_capture = true,
            Ok(false) => {}
            Err(problem) => self.hotkey_error = Some(problem),
        }
    }

    fn start_external_session(&mut self) {
        self.pending_capture = false;
        let Some(snapshot) = self.client.snapshot() else {
            self.clear_editor();
            return;
        };
        let resuming = self.needs_retarget && snapshot.phase == Phase::Paused(Owner::VoiceKeyboard);
        if !resuming && snapshot.phase != Phase::Idle {
            self.clear_editor();
            return;
        }
        let intent = if resuming {
            Intent::Resume(Owner::VoiceKeyboard)
        } else {
            Intent::Start(Owner::VoiceKeyboard)
        };
        match self.client.send(intent) {
            Ok(_) => {
                if !resuming {
                    self.voice_metrics.begin(snapshot.transcript.committed());
                    self.dropped_chunks.store(0, Ordering::Relaxed);
                }
                self.input_ready = true;
                self.needs_retarget = false;
                self.last_sent_text = None;
                self.last_delivered_text = None;
                self.retry_after = None;
                self.hotkey_error = None;
                self.voice_palette = true;
                self.pending_start = !resuming;
            }
            Err(problem) => {
                self.hotkey_error = Some(format!("Cannot start dictation: {problem:?}"));
                self.clear_editor();
            }
        }
    }

    fn sync_editor(&mut self) {
        if !self.input_ready || self.retry_after.is_some_and(|until| Instant::now() < until) {
            return;
        }
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        let revision = snapshot.transcript.revision();
        if self.last_sent_text == Some(revision) {
            return;
        }
        let request = EditorCommand::Update {
            committed: snapshot.transcript.committed().to_owned(),
            partial: snapshot.transcript.partial().to_owned(),
            generation: snapshot.transcript.generation(),
            revision,
            queued_at: Instant::now(),
        };
        match self.input.offer(request) {
            Ok(true) => self.last_sent_text = Some(revision),
            Ok(false) => {}
            Err(problem) => self.pause_for_editor_error(problem),
        }
    }

    fn clear_editor(&mut self) {
        self.input_ready = false;
        self.pending_capture = false;
        self.needs_retarget = false;
        self.last_sent_text = None;
        self.last_delivered_text = None;
        self.retry_after = None;
        self.voice_metrics.reset();
        self.input.release();
    }

    fn pause_for_editor_error(&mut self, problem: String) {
        self.hotkey_error = Some(problem);
        self.voice_metrics.warning();
        self.input_ready = false;
        self.needs_retarget = true;
        self.retry_after = None;
        self.input.release();
        match self.client.snapshot().map(|state| state.phase) {
            Some(Phase::Capturing(Owner::VoiceKeyboard)) => {
                let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
            }
            Some(Phase::Paused(Owner::VoiceKeyboard)) => {}
            Some(Phase::Idle) if self.pending_start => {}
            _ => {
                self.voice_palette = false;
                self.clear_editor();
            }
        }
    }
}

impl eframe::App for DesktopApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.tick(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let focused = ui.input(|input| input.focused);
        if self.had_focus
            && !focused
            && self
                .client
                .snapshot()
                .is_some_and(|snapshot| snapshot.phase == Phase::Capturing(Owner::ActivityLive))
        {
            let _ = self.client.send(Intent::Backgrounded(Owner::ActivityLive));
        }
        self.had_focus = focused;

        let mut chrome = DesktopChrome {
            client: &self.client,
            model_dir: &self.model_dir,
            import_notice: &mut self.import_notice,
            microphones: &mut self.microphones,
            microphone_name: &self.microphone_name,
            microphone_level: &self.microphone_level,
            capturing: self.capture.is_some(),
            updater: &mut self.updater,
        };
        self.view
            .ui_with(ui, &mut |slot, content| chrome.render(slot, content));
        // Render deferred OSD only in an egui UI pass. The hidden root is
        // explicitly painted while dictating, so the child viewport survives.
        self.show_palette(ui.ctx());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.capture = None;
        self.microphone_level.store(0, Ordering::Release);
        self.view.close();
    }
}

#[cfg(test)]
mod tests {
    use super::data_subdir;

    #[test]
    fn stable_and_nightly_have_separate_settings_folders() {
        assert_eq!(data_subdir(None), "Iris Live");
        assert_eq!(data_subdir(Some("stable")), "Iris Live");
        assert_eq!(data_subdir(Some("nightly")), "Iris Live Nightly");
    }
}
