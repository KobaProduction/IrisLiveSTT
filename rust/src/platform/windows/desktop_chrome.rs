//! Platform-specific controls rendered in shared egui page slots.
//! Audio, model paths and update transport remain owned by Windows adapters.
use crate::{
    audio::{AudioSourceInfo, CaptureMonitor, MicStream},
    model_dialog,
    model_downloads::ModelDownloads,
    updates::WindowsUpdater,
};
use eframe::egui;
use iris_live_stt_application::Intent;
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_client_ui::PlatformSlot;
use iris_live_stt_domain::{Phase, settings::Locale};
use iris_live_stt_infrastructure::ModelDirectory;
use std::sync::{Arc, atomic::Ordering};

pub struct DesktopChrome<'a> {
    pub client: &'a ClientHandle,
    pub model_dir: &'a ModelDirectory,
    pub import_notice: &'a mut Option<String>,
    pub microphones: &'a mut Vec<String>,
    pub microphone_name: &'a str,
    pub monitor: &'a Arc<CaptureMonitor>,
    pub source: Option<&'a AudioSourceInfo>,
    pub capturing: bool,
    pub updater: &'a mut WindowsUpdater,
    pub downloads: &'a mut ModelDownloads,
}

impl DesktopChrome<'_> {
    pub fn render(&mut self, slot: PlatformSlot, ui: &mut egui::Ui) {
        match slot {
            PlatformSlot::ModelImport => self.model_import(ui),
            PlatformSlot::Microphone => self.microphone(ui),
            PlatformSlot::Updates => self.updater.show(ui),
        }
    }

    fn model_import(&mut self, ui: &mut egui::Ui) {
        let idle = self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.phase == Phase::Idle);
        let russian = self
            .client
            .snapshot()
            .is_some_and(|snapshot| snapshot.settings.locale == Locale::Russian);
        if ui
            .add_enabled(
                idle,
                egui::Button::new(if russian {
                    "Импортировать .tzf / Silero VAD…"
                } else {
                    "Import .tzf / Silero VAD…"
                })
                .truncate(),
            )
            .clicked()
        {
            let result = self.import_selected_model();
            *self.import_notice = Some(result);
        }
        if let Some(message) = self.import_notice.as_deref() {
            ui.label(message);
        }
        self.downloads.show(ui, self.client, self.model_dir);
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

    fn microphone(&mut self, ui: &mut egui::Ui) {
        let Some(snapshot) = self.client.snapshot() else {
            return;
        };
        let chosen = snapshot.settings.microphone_device.as_deref();
        let idle = snapshot.phase == Phase::Idle;
        let label = chosen.unwrap_or("Системный микрофон");
        ui.label(if snapshot.settings.locale == Locale::Russian {
            "Источник звука"
        } else {
            "Audio input"
        });
        ui.horizontal_wrapped(|row| {
            row.add_enabled_ui(idle, |row| {
                egui::ComboBox::from_id_salt("iris-microphone-source")
                    .width(row.available_width().clamp(1.0, 300.0))
                    .selected_text(label)
                    .truncate()
                    .show_ui(row, |choices| {
                        if choices
                            .selectable_label(chosen.is_none(), "Системный микрофон")
                            .clicked()
                        {
                            let _ = self.client.send(Intent::SetMicrophoneDevice(None));
                        }
                        for name in self.microphones.iter() {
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
            if row
                .button("Обновить")
                .on_hover_text("Обновить список микрофонов")
                .clicked()
            {
                *self.microphones = MicStream::device_names().unwrap_or_default();
            }
        });
        self.microphone_details(ui, chosen, snapshot.settings.microphone_meter);
        ui.separator();
    }

    fn microphone_details(&self, ui: &mut egui::Ui, chosen: Option<&str>, show_meter: bool) {
        if let Some(source) = self.source {
            ui.label(format!(
                "{} · {} Hz · {} ch · {}",
                source.name, source.rate, source.channels, source.format
            ));
            let clipped = self.monitor.clipped.load(Ordering::Relaxed);
            let dropped = self.monitor.dropped.load(Ordering::Relaxed);
            if clipped > 0 || dropped > 0 {
                ui.colored_label(
                    egui::Color32::from_rgb(240, 170, 95),
                    format!("Clipped samples: {clipped} · Dropped PCM packets: {dropped}"),
                );
            }
        } else {
            ui.weak(chosen.unwrap_or(self.microphone_name));
        }
        if !show_meter {
            return;
        }
        if !self.capturing {
            ui.weak(
                if self
                    .client
                    .snapshot()
                    .is_some_and(|snapshot| snapshot.settings.locale == Locale::Russian)
                {
                    "Peak/RMS: уровни звука отображаются во время записи."
                } else {
                    "Peak/RMS: sound levels are displayed during recording."
                },
            );
            return;
        }
        let level = if self.capturing {
            f32::from_bits(self.monitor.peak.load(Ordering::Acquire))
        } else {
            0.0
        };
        let rms = if self.capturing {
            f32::from_bits(self.monitor.rms.load(Ordering::Acquire))
        } else {
            0.0
        };
        if ui.available_width() < 360.0 {
            // Fixed-width meter rows must not force narrow viewports wider.
            ui.label("Peak");
            ui.add(
                egui::ProgressBar::new(level.clamp(0.0, 1.0)).desired_width(ui.available_width()),
            );
            ui.label("RMS");
            ui.add(egui::ProgressBar::new(rms.clamp(0.0, 1.0)).desired_width(ui.available_width()));
        } else {
            ui.horizontal(|row| {
                row.label("Peak");
                row.add(egui::ProgressBar::new(level.clamp(0.0, 1.0)).desired_width(140.0));
                row.label("RMS");
                row.add(egui::ProgressBar::new(rms.clamp(0.0, 1.0)).desired_width(115.0));
            });
        }
    }
}
