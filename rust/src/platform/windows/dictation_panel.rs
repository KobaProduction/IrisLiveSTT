//! Windows always-on-top dictation OSD. A separate egui viewport projects the
//! core snapshot; its actions return to the desktop owner over a typed queue.
use eframe::egui::{self, ViewportBuilder, ViewportId};
use iris_live_stt_application::Snapshot;
use iris_live_stt_domain::{Owner, Phase, settings::Locale};
use std::sync::mpsc::Sender;

const TITLE: &str = "Iris Live · Диктовка";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Pause,
    Resume,
    Stop,
    DismissError,
}

pub fn show(
    ctx: &egui::Context,
    snapshot: &Snapshot,
    levels: &[f32],
    problem: Option<&str>,
    sender: &Sender<Action>,
) {
    let show_problem = problem.is_some() || snapshot.last_error.is_some();
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size(if show_problem {
            [570.0, 300.0]
        } else {
            [500.0, 182.0]
        })
        .with_min_inner_size([420.0, 170.0])
        .with_position([24.0, 36.0])
        .with_taskbar(false)
        .with_resizable(false)
        .with_decorations(false)
        .with_active(false)
        .with_always_on_top();
    let snapshot = snapshot.clone();
    let levels = levels.to_vec();
    let problem = problem.map(str::to_owned);
    let sender = sender.clone();
    ctx.show_viewport_deferred(
        ViewportId::from_hash_of("iris-voice-osd"),
        builder,
        move |ui, _| panel(ui, &snapshot, &levels, problem.as_deref(), &sender),
    );
}

fn panel(
    ui: &mut egui::Ui,
    snapshot: &Snapshot,
    levels: &[f32],
    problem: Option<&str>,
    sender: &Sender<Action>,
) {
    let russian = snapshot.settings.locale == Locale::Russian;
    let active = snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard);
    let paused = snapshot.phase == Phase::Paused(Owner::VoiceKeyboard);
    let color = if active {
        egui::Color32::from_rgb(25, 197, 149)
    } else {
        egui::Color32::from_rgb(176, 178, 191)
    };
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(25, 29, 42))
        .corner_radius(egui::CornerRadius::same(12))
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            header(ui, active, russian, color, sender);
            draw_levels(ui, levels, color);
            status(ui, snapshot, problem);
            controls(ui, active, paused, russian, sender);
        });
    if let Some(error) = problem.or(snapshot.last_error.as_deref()) {
        show_error(ui.ctx(), error, russian, sender);
    }
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    // The waveform has its own viewport and should repaint even when the main
    // Iris window is hidden in the tray.
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(40));
}

fn header(
    ui: &mut egui::Ui,
    active: bool,
    russian: bool,
    color: egui::Color32,
    sender: &Sender<Action>,
) {
    ui.horizontal(|ui| {
        ui.colored_label(color, if active { "● REC" } else { "●" });
        ui.strong(if russian {
            "Iris Live · Диктовка"
        } else {
            "Iris Live · Dictation"
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("✕").clicked() {
                send_action(ui.ctx(), sender, Action::Stop);
            }
        });
    });
}

fn status(ui: &mut egui::Ui, snapshot: &Snapshot, problem: Option<&str>) {
    if let Some(error) = problem.or(snapshot.last_error.as_deref()) {
        ui.colored_label(egui::Color32::from_rgb(250, 124, 114), error);
    } else {
        let partial = snapshot.transcript.partial();
        ui.label(if partial.is_empty() {
            "Ctrl+Alt+Space"
        } else {
            partial
        });
    }
}

fn controls(ui: &mut egui::Ui, active: bool, paused: bool, russian: bool, sender: &Sender<Action>) {
    ui.horizontal(|ui| {
        let toggle = match (active, russian) {
            (true, true) => "Пауза",
            (true, false) => "Pause",
            (false, true) => "Продолжить",
            (false, false) => "Resume",
        };
        if ui
            .add_enabled(active || paused, egui::Button::new(toggle))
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
        let stop = if russian {
            "Остановить"
        } else {
            "Stop"
        };
        if ui.button(stop).clicked() {
            send_action(ui.ctx(), sender, Action::Stop);
        }
    });
}

fn show_error(ctx: &egui::Context, error: &str, russian: bool, sender: &Sender<Action>) {
    egui::Modal::new(egui::Id::unique("iris-voice-error"))
        .backdrop_color(egui::Color32::from_black_alpha(185))
        .show(ctx, |ui| {
            ui.set_min_width(390.0);
            ui.heading(if russian {
                "Ошибка диктовки"
            } else {
                "Dictation error"
            });
            ui.separator();
            ui.label(error);
            if ui.button(if russian { "Понятно" } else { "OK" }).clicked() {
                send_action(ui.ctx(), sender, Action::DismissError);
            }
        });
}

fn send_action(ctx: &egui::Context, sender: &Sender<Action>, action: Action) {
    if sender.send(action).is_ok() {
        // Child viewports have their own event loop. Wake the hidden parent,
        // whose single session owner processes Pause/Resume/Stop.
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn draw_levels(ui: &mut egui::Ui, values: &[f32], color: egui::Color32) {
    let width = ui.available_width();
    let (rectangle, _) = ui.allocate_exact_size(egui::vec2(width, 42.0), egui::Sense::hover());
    let count = values.len().max(1);
    let bar_width = (width / count as f32 - 3.0).max(1.0);
    for (index, amplitude) in values.iter().enumerate() {
        let height = 3.0 + amplitude.clamp(0.0, 1.0) * 35.0;
        let x = rectangle.left() + index as f32 * width / count as f32;
        let y = rectangle.center().y;
        ui.painter().rect_filled(
            egui::Rect::from_center_size(egui::pos2(x, y), egui::vec2(bar_width, height)),
            2.0,
            color,
        );
    }
}
