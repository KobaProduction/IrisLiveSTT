//! User-requested, integrity-checked upstream model downloads.
//! The network/format/file transaction is infrastructure-owned; only
//! selection, status and GUI thread notifications live in this adapter.
use eframe::egui;
use iris_live_stt_application::Intent;
use iris_live_stt_client_core::ClientHandle;
use iris_live_stt_domain::{Phase, settings::Locale};
use iris_live_stt_infrastructure::{
    ModelDirectory,
    model_catalog::{self, AVAILABLE, AvailablePack},
};
use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

enum State {
    Idle,
    Downloading { id: &'static str, bytes: u64 },
    Installed(&'static str),
    Failed(String),
}

enum Event {
    Progress(u64),
    Finished(&'static str, Result<String, String>),
}

pub struct ModelDownloads {
    selection: usize,
    state: State,
    events: Receiver<Event>,
    sender: Sender<Event>,
    repaint: egui::Context,
    pending_refresh: bool,
}

impl ModelDownloads {
    pub fn new(repaint: egui::Context) -> Self {
        let (sender, events) = mpsc::channel();
        Self {
            selection: 0,
            state: State::Idle,
            events,
            sender,
            repaint,
            pending_refresh: false,
        }
    }

    pub fn poll(&mut self, client: &ClientHandle) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Progress(bytes) => {
                    if let State::Downloading { bytes: count, .. } = &mut self.state {
                        *count = bytes;
                    }
                }
                Event::Finished(id, Ok(_)) => {
                    self.state = State::Installed(id);
                    self.pending_refresh = true;
                }
                Event::Finished(_, Err(error)) => self.state = State::Failed(error),
            }
        }
        if self.pending_refresh
            && client
                .snapshot()
                .is_some_and(|snapshot| snapshot.phase == Phase::Idle)
            && client.send(Intent::RefreshModels).is_ok()
        {
            self.pending_refresh = false;
        }
    }

    fn start(&mut self, pack: AvailablePack, model_dir: ModelDirectory) {
        let sender = self.sender.clone();
        let repaint = self.repaint.clone();
        self.state = State::Downloading {
            id: pack.id,
            bytes: 0,
        };
        let job = thread::Builder::new()
            .name("iris-model-download".into())
            .spawn(move || {
                let mut last_update = 0_u64;
                let result = model_catalog::download(&pack, &model_dir, |bytes| {
                    if bytes.saturating_sub(last_update) >= 512 * 1024 {
                        last_update = bytes;
                        let _ = sender.send(Event::Progress(bytes));
                        repaint.request_repaint();
                    }
                });
                let _ = sender.send(Event::Finished(pack.id, result));
                repaint.request_repaint();
            });
        if let Err(error) = job {
            self.state = State::Failed(format!("Could not start model download: {error}"));
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, client: &ClientHandle, model_dir: &ModelDirectory) {
        self.poll(client);
        let Some(snapshot) = client.snapshot() else {
            return;
        };
        let russian = snapshot.settings.locale == Locale::Russian;
        let idle = snapshot.phase == Phase::Idle;
        let busy = matches!(self.state, State::Downloading { .. });
        ui.separator();
        ui.strong(if russian {
            "Загрузить из tinyasr"
        } else {
            "Download from tinyasr"
        });
        ui.weak(if russian {
            "Официальные модели из закреплённого исходного репозитория. Файлы проверяются перед установкой."
        } else {
            "Models from a pinned upstream revision. Files are verified before installation."
        });
        self.choose_pack(ui, busy, russian);
        let pack = AVAILABLE[self.selection];
        let installed = snapshot.models.iter().any(|model| model.id == pack.id);
        ui.horizontal_wrapped(|row| {
            row.label(format!(
                "{} · {} MiB",
                pack.languages,
                pack.compressed_bytes / 1_048_576
            ));
            if installed {
                row.weak(if russian {
                    "Установлена"
                } else {
                    "Installed"
                });
            } else if row
                .add_enabled(
                    idle && !busy,
                    egui::Button::new(if russian {
                        "Скачать"
                    } else {
                        "Download"
                    }),
                )
                .clicked()
            {
                self.start(pack, model_dir.clone());
            }
        });
        self.status(ui, russian);
    }

    fn choose_pack(&mut self, ui: &mut egui::Ui, busy: bool, russian: bool) {
        let selected = AVAILABLE[self.selection];
        ui.add_enabled_ui(!busy, |ui| {
            egui::ComboBox::from_id_salt("iris-remote-model-catalog")
                .selected_text(format!("{} · {}", selected.id, selected.languages))
                .width(ui.available_width().clamp(1.0, 360.0))
                .truncate()
                .show_ui(ui, |choices| {
                    for (index, pack) in AVAILABLE.iter().enumerate() {
                        choices.selectable_value(
                            &mut self.selection,
                            index,
                            format!("{} · {}", pack.id, pack.languages),
                        );
                    }
                });
        });
        ui.small(if russian {
            "Загрузка выполняется только по нажатию кнопки."
        } else {
            "Downloads start only when you click Download."
        });
    }

    fn status(&self, ui: &mut egui::Ui, russian: bool) {
        match &self.state {
            State::Idle => {}
            State::Downloading { id, bytes } => {
                let max = AVAILABLE
                    .iter()
                    .find(|pack| pack.id == *id)
                    .map_or(1, |pack| pack.uncompressed_bytes);
                let percent = bytes.saturating_mul(100) / max;
                ui.horizontal(|row| {
                    row.spinner();
                    row.label(format!(
                        "{id}: {} · {}%",
                        if russian {
                            "Загрузка"
                        } else {
                            "Downloading"
                        },
                        percent
                    ));
                });
            }
            State::Installed(id) => {
                ui.label(format!(
                    "{id}: {}",
                    if russian {
                        "модель проверена и установлена"
                    } else {
                        "verified and installed"
                    }
                ));
            }
            State::Failed(problem) => {
                ui.colored_label(
                    egui::Color32::from_rgb(235, 115, 115),
                    format!(
                        "{}: {problem}",
                        if russian {
                            "Ошибка загрузки"
                        } else {
                            "Download failed"
                        }
                    ),
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{AVAILABLE, ModelDownloads, State};
    use eframe::egui;

    #[test]
    fn catalog_starts_idle_and_has_a_real_selection() {
        let downloads = ModelDownloads::new(egui::Context::default());
        assert!(matches!(downloads.state, State::Idle));
        assert!(AVAILABLE.get(downloads.selection).is_some());
    }
}
