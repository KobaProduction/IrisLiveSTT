//! Small nonactivating voice meter: external text goes to its editor, never
//! to this viewport. Buttons send typed commands to the session owner.
use eframe::egui::{self, ViewportBuilder, ViewportId};
use iris_live_stt_application::Snapshot;
use iris_live_stt_domain::{Owner, Phase};
use std::sync::mpsc::Sender;

const TITLE: &str = "Iris Live";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Pause,
    Resume,
    Stop,
}

pub fn show(ctx: &egui::Context, snapshot: &Snapshot, levels: &[f32], sender: &Sender<Action>) {
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([300.0, 76.0])
        .with_min_inner_size([300.0, 76.0])
        .with_position([24.0, 36.0])
        .with_taskbar(false)
        .with_resizable(false)
        .with_decorations(false)
        .with_active(false)
        .with_always_on_top();
    let active = snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard);
    let paused = snapshot.phase == Phase::Paused(Owner::VoiceKeyboard);
    let levels = levels.to_vec();
    let sender = sender.clone();
    ctx.show_viewport_deferred(
        ViewportId::from_hash_of("iris-voice-osd"),
        builder,
        move |ui, _| panel(ui, &levels, active, paused, &sender),
    );
}

fn panel(ui: &mut egui::Ui, levels: &[f32], active: bool, paused: bool, sender: &Sender<Action>) {
    let color = if active {
        egui::Color32::from_rgb(39, 203, 157)
    } else {
        egui::Color32::from_gray(121)
    };
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(23, 28, 38))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_min_size(egui::vec2(278.0, 54.0));
            ui.horizontal_centered(|ui| {
                draw_levels(ui, levels, color);
                let label = if active { "⏸" } else { "▶" };
                if ui
                    .add_enabled(
                        active || paused,
                        egui::Button::new(label).min_size([32.0, 32.0].into()),
                    )
                    .on_hover_text(if active {
                        "Пауза"
                    } else {
                        "Продолжить"
                    })
                    .clicked()
                {
                    send_action(
                        ui.ctx(),
                        sender,
                        if active {
                            Action::Pause
                        } else {
                            Action::Resume
                        },
                    );
                }
                if ui.button("✕").on_hover_text("Остановить").clicked() {
                    send_action(ui.ctx(), sender, Action::Stop);
                }
            });
        });
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(40));
}

fn send_action(ctx: &egui::Context, sender: &Sender<Action>, action: Action) {
    if sender.send(action).is_ok() {
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn draw_levels(ui: &mut egui::Ui, values: &[f32], color: egui::Color32) {
    let (rectangle, _) = ui.allocate_exact_size(egui::vec2(198.0, 38.0), egui::Sense::hover());
    let latest = values
        .iter()
        .rev()
        .take(26)
        .rev()
        .copied()
        .collect::<Vec<_>>();
    let count = latest.len().max(1);
    let step = rectangle.width() / count as f32;
    for (index, amplitude) in latest.iter().enumerate() {
        let height = 3.0 + amplitude.clamp(0.0, 1.0) * 32.0;
        let x = rectangle.left() + index as f32 * step;
        ui.painter().rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(x, rectangle.center().y),
                egui::vec2((step - 2.0).max(1.0), height),
            ),
            1.5,
            color,
        );
    }
}
