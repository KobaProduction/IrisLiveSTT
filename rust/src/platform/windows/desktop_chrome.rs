//! Platform-specific controls rendered in shared egui page slots.
//! Audio, model paths and update transport remain owned by Windows adapters.
use crate::{audio::MicStream, model_dialog, updates::WindowsUpdater};
use eframe::egui;
use iris_live_stt_application::Intent;
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_client_ui::PlatformSlot;
use iris_live_stt_domain::{Phase, settings::Locale};
use iris_live_stt_infrastructure::ModelDirectory;
use std::sync::{
    Arc,
    atomic::{AtomicU32, Ordering},
};

pub struct DesktopChrome<'a> {
    pub client: &'a ClientHandle,
    pub model_dir: &'a ModelDirectory,
    pub import_notice: &'a mut Option<String>,
    pub microphones: &'a mut Vec<String>,
    pub microphone_name: &'a str,
    pub microphone_level: &'a Arc<AtomicU32>,
    pub capturing: bool,
    pub updater: &'a mut WindowsUpdater,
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
        if ui
            .add_enabled(idle, egui::Button::new("Импорт модели .tzf / Silero VAD…"))
            .clicked()
        {
            let result = self.import_selected_model();
            *self.import_notice = Some(result);
        }
        if let Some(message) = self.import_notice.as_deref() {
            ui.label(message);
        }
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
                    .width(row.available_width().min(300.0).max(170.0))
                    .selected_text(label)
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
        if snapshot.settings.microphone_meter {
            let device = chosen.unwrap_or(self.microphone_name);
            ui.add(egui::Label::new(egui::RichText::new(device).weak()).truncate());
            let level = if self.capturing {
                f32::from_bits(self.microphone_level.load(Ordering::Acquire))
            } else {
                0.0
            };
            ui.add(egui::ProgressBar::new(level.clamp(0.0, 1.0)).desired_width(160.0));
        }
        ui.separator();
    }
}
