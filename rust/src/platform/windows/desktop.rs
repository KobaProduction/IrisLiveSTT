//! Blazer-style eframe shell: one Rust core, one egui view, Windows WASAPI.
use crate::{
    audio::MicStream,
    dictation_panel,
    focused_input::{EditorTarget, TextCursor},
    hotkey::HotkeyListener,
    model_dialog,
    tray::{Action as TrayAction, Tray},
};
use eframe::egui;
use iris_live_stt_application::{Intent, SpeechApplication};
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_client_ui::SpeechView;
use iris_live_stt_domain::{Owner, Phase, settings::Locale};
use iris_live_stt_infrastructure::{ModelDirectory, NativeRecognizer, RedbSettingsStore};
use iris_live_stt_presentation::Controller;
use iris_live_stt_presentation::Screen;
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
    model_dir: ModelDirectory,
    import_notice: Option<String>,
    microphones: Vec<String>,
    hotkey: Option<HotkeyListener>,
    hotkey_error: Option<String>,
    editor: Option<EditorTarget>,
    text_cursor: TextCursor,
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
}

impl DesktopApp {
    fn new(
        view: SpeechView,
        client: ClientHandle,
        repaint: egui::Context,
        model_dir: ModelDirectory,
        close_signal: PathBuf,
    ) -> Result<Self, String> {
        let tray = Tray::new(&repaint).map_err(|error| error.to_string())?;
        let (errors_tx, errors) = mpsc::channel();
        let (palette_tx, palette_rx) = mpsc::channel();
        let hotkey = HotkeyListener::register(repaint.clone());
        let (hotkey, hotkey_error) = match hotkey {
            Ok(listener) => (Some(listener), None),
            Err(problem) => (None, Some(problem)),
        };
        let show_initial_error = hotkey_error.is_some();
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
            model_dir,
            import_notice: None,
            microphones: MicStream::device_names().unwrap_or_default(),
            hotkey,
            hotkey_error,
            editor: None,
            text_cursor: TextCursor::default(),
            voice_palette: show_initial_error,
            pending_start: false,
            pending_stop: false,
            stop_after_start: false,
            palette_tx,
            palette_rx,
            waveform: VecDeque::from(vec![0.0; 40]),
            tray,
            exit_requested: false,
            close_signal,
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
        self.process_palette_actions();
        self.update_capture();
        self.reconcile_voice_session();
        self.insert_committed_text();
        self.update_waveform();
        self.show_palette(ctx);
        // Installer requests are stored in the protected installation
        // directory, including while the main window is hidden in the tray.
        ctx.request_repaint_after(std::time::Duration::from_millis(
            if self.capture.is_some() || self.voice_palette {
                80
            } else {
                250
            },
        ));
        if self.voice_palette {
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        }
    }

    fn show_palette(&mut self, ctx: &egui::Context) {
        if let (true, Some(snapshot)) = (self.voice_palette, self.client.snapshot()) {
            dictation_panel::show(
                ctx,
                &snapshot,
                self.waveform.make_contiguous(),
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
        if self.pending_start && snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard) {
            self.pending_start = false;
            if self.stop_after_start {
                self.stop_after_start = false;
                self.pending_stop = self.client.send(Intent::Stop(Owner::VoiceKeyboard)).is_ok();
            }
        }
        if self.pending_start && snapshot.phase == Phase::Idle && snapshot.last_error.is_some() {
            self.pending_start = false;
            self.stop_after_start = false;
            self.hotkey_error = snapshot.last_error;
        }
        if self.pending_stop && snapshot.phase == Phase::Idle {
            self.pending_stop = false;
            self.stop_after_start = false;
            self.voice_palette = false;
            self.editor = None;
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
                let _ = self.client.send(Intent::Resume(Owner::VoiceKeyboard));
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
                self.editor = None;
                self.hotkey_error = None;
            }
            (dictation_panel::Action::DismissError, _) => {
                self.hotkey_error = None;
                let _ = self.client.send(Intent::DismissError);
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
            if self.pending_start || self.pending_stop {
                continue;
            }
            let target = match self.client.snapshot().map(|state| state.phase) {
                Some(Phase::Idle) => EditorTarget::capture(),
                Some(
                    Phase::Capturing(Owner::VoiceKeyboard) | Phase::Paused(Owner::VoiceKeyboard),
                ) => EditorTarget::capture()
                    .or_else(|_| self.editor.clone().ok_or("Select a text field".into())),
                _ => Err("Stop the current dictation before using the global hotkey".into()),
            };
            match target {
                Ok(target) => self.toggle_dictation(target),
                Err(problem) => {
                    self.hotkey_error = Some(problem);
                    self.voice_palette = true;
                }
            }
        }
    }

    fn toggle_dictation(&mut self, target: EditorTarget) {
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        match snapshot.phase {
            Phase::Idle if snapshot.selected_model.is_some() => {
                match self.client.send(Intent::Start(Owner::VoiceKeyboard)) {
                    Ok(_) => {
                        self.text_cursor.begin(
                            snapshot.transcript.committed(),
                            snapshot.transcript.generation(),
                        );
                        self.editor = Some(target);
                        self.hotkey_error = None;
                        self.voice_palette = true;
                        self.pending_start = true;
                    }
                    Err(problem) => {
                        self.hotkey_error = Some(format!("Cannot start dictation: {problem:?}"))
                    }
                }
            }
            Phase::Capturing(Owner::VoiceKeyboard) => {
                self.retarget_editor(&target, &snapshot);
                let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
            }
            Phase::Paused(Owner::VoiceKeyboard) => {
                self.retarget_editor(&target, &snapshot);
                let _ = self.client.send(Intent::Resume(Owner::VoiceKeyboard));
            }
            _ => {
                self.hotkey_error = Some("Выберите модель или завершите текущую запись".into());
                self.voice_palette = true;
            }
        }
    }

    fn retarget_editor(
        &mut self,
        candidate: &EditorTarget,
        snapshot: &iris_live_stt_application::Snapshot,
    ) {
        let changed = self
            .editor
            .as_ref()
            .is_none_or(|old| !old.is_same_editor(candidate).unwrap_or(false));
        if changed {
            self.editor = Some(candidate.clone());
            self.text_cursor.begin(
                snapshot.transcript.committed(),
                snapshot.transcript.generation(),
            );
        }
    }

    fn insert_committed_text(&mut self) {
        let Some(target) = self.editor.clone() else {
            return;
        };
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        let committed = snapshot.transcript.committed();
        let pending = self
            .text_cursor
            .pending(committed, snapshot.transcript.generation());
        match pending {
            Ok("") => {}
            Ok(delta) => self.inject_delta(&target, delta, committed),
            Err(problem) => self.pause_for_editor_error(problem),
        }
    }

    fn inject_delta(&mut self, target: &EditorTarget, delta: &str, committed: &str) {
        match target.can_write() {
            Ok(false) => {}
            Ok(true) => {
                // Never replay a partial or failed keyboard injection: even
                // error returns can follow some successfully delivered keys.
                self.text_cursor.advance(committed);
                if let Err(problem) = target.send(delta) {
                    self.pause_for_editor_error(problem);
                }
            }
            Err(problem) => self.pause_for_editor_error(problem),
        }
    }

    fn pause_for_editor_error(&mut self, problem: String) {
        self.hotkey_error = Some(problem);
        if self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard))
        {
            let _ = self.client.send(Intent::Pause(Owner::VoiceKeyboard));
        }
    }

    fn show_model_import(&mut self, ui: &mut egui::Ui) {
        let idle = self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.phase == Phase::Idle);
        ui.horizontal(|row| {
            if row
                .add_enabled(idle, egui::Button::new("Импорт модели .tzf / Silero VAD…"))
                .clicked()
            {
                self.import_notice = Some(self.import_selected_model());
            }
        });
        if let Some(message) = &self.import_notice {
            ui.label(message);
        }
        ui.separator();
    }

    fn import_selected_model(&self) -> String {
        let Some(selected) = model_dialog::select_model_file() else {
            return "Импорт отменён".into();
        };
        match self.model_dir.import_file(&selected) {
            Ok(name) => {
                let _ = self.client.send(Intent::RefreshModels);
                format!("Импортировано: {name}")
            }
            Err(error) => format!("Ошибка импорта: {}", error.detail),
        }
    }

    fn show_microphone_status(&mut self, ui: &mut egui::Ui) {
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        let chosen = snapshot.settings.microphone_device.as_deref();
        let idle = snapshot.phase == Phase::Idle;
        let label = chosen.unwrap_or("Системный микрофон");
        ui.horizontal_wrapped(|row| {
            row.label("Источник звука:");
            row.add_enabled_ui(idle, |row| {
                egui::ComboBox::from_id_salt("iris-microphone-source")
                    .selected_text(label)
                    .show_ui(row, |choices| {
                        if choices
                            .selectable_label(chosen.is_none(), "Системный микрофон")
                            .clicked()
                        {
                            let _ = self.client.send(Intent::SetMicrophoneDevice(None));
                        }
                        for name in &self.microphones {
                            if choices
                                .selectable_label(chosen == Some(name), name)
                                .clicked()
                            {
                                let _ = self
                                    .client
                                    .send(Intent::SetMicrophoneDevice(Some(name.clone())));
                            }
                        }
                    });
            });
            if row.button("↻").clicked() {
                self.microphones = MicStream::device_names().unwrap_or_default();
            }
        });
        self.show_microphone_meter(ui, chosen);
    }

    fn show_microphone_meter(&self, ui: &mut egui::Ui, chosen: Option<&str>) {
        if !self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.settings.microphone_meter)
        {
            return;
        }
        let level = if self.capture.is_some() {
            f32::from_bits(self.microphone_level.load(Ordering::Acquire))
        } else {
            0.0
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(if self.view.locale() == Locale::Russian {
                "Микрофон:"
            } else {
                "Microphone:"
            });
            ui.weak(chosen.unwrap_or(&self.microphone_name));
            ui.add(egui::ProgressBar::new(level.clamp(0.0, 1.0)).desired_width(100.0));
        });
        ui.separator();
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
        if self.view.screen() == Screen::Settings {
            self.show_microphone_status(ui);
        }
        if self.view.screen() == Screen::Models {
            self.show_model_import(ui);
        }
        if let Some(error) = &self.hotkey_error {
            ui.colored_label(egui::Color32::from_rgb(240, 110, 110), error);
        }
        self.view.ui(ui);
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
