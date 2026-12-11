//! Responsive nonactivating bottom-of-screen voice meter. Recognition text
//! never enters this viewport; only counters, audio level and actions do.
use crate::voice_metrics::VoiceSample;
use eframe::egui::{self, ViewportBuilder, ViewportId};
use iris_live_stt_application::Snapshot;
use iris_live_stt_domain::{Owner, Phase, settings::Locale};
use std::sync::mpsc::Sender;

const TITLE: &str = "Iris Live";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Action {
    Pause,
    Resume,
    Stop,
}

struct PanelState {
    active: bool,
    paused: bool,
    russian: bool,
    language: String,
    metrics: VoiceSample,
    warning: Option<String>,
}

pub fn show(
    ctx: &egui::Context,
    snapshot: &Snapshot,
    levels: &[f32],
    metrics: VoiceSample,
    warning: Option<&str>,
    sender: &Sender<Action>,
) {
    let (width, position) = bottom_position(ctx);
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([width, 72.0])
        .with_min_inner_size([width, 72.0])
        .with_position([position.x, position.y])
        .with_taskbar(false)
        .with_resizable(false)
        .with_decorations(false)
        .with_active(false)
        .with_always_on_top();
    let active = snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard);
    let paused = snapshot.phase == Phase::Paused(Owner::VoiceKeyboard);
    let russian = snapshot.settings.locale == Locale::Russian;
    let language = if snapshot.settings.language_selection.is_automatic() {
        "AUTO".to_owned()
    } else {
        snapshot
            .settings
            .language_selection
            .selected()
            .iter()
            .map(|code| code.as_str().to_ascii_uppercase())
            .collect::<Vec<_>>()
            .join("+")
    };
    let levels = levels.to_vec();
    let sender = sender.clone();
    let state = PanelState {
        active,
        paused,
        russian,
        language,
        metrics,
        warning: warning.map(str::to_owned),
    };
    ctx.show_viewport_deferred(
        ViewportId::from_hash_of("iris-voice-osd"),
        builder,
        move |ui, _| panel(ui, &levels, &state, &sender),
    );
}

fn bottom_position(ctx: &egui::Context) -> (f32, egui::Pos2) {
    let monitor = ctx
        .input(|input| input.viewport().monitor_size)
        .unwrap_or(egui::vec2(900.0, 600.0));
    position_for_monitor(monitor)
}

fn position_for_monitor(monitor: egui::Vec2) -> (f32, egui::Pos2) {
    let width = (monitor.x * 0.44)
        .clamp(345.0, 540.0)
        .min((monitor.x - 24.0).max(240.0));
    let x = (monitor.x - width).max(0.0) * 0.5;
    let y = (monitor.y - 72.0 - 82.0).max(12.0);
    (width, egui::pos2(x, y))
}

fn panel(ui: &mut egui::Ui, levels: &[f32], state: &PanelState, sender: &Sender<Action>) {
    let PanelState {
        active,
        paused,
        russian,
        language,
        metrics,
        warning,
    } = state;
    let (active, paused, russian, metrics) = (*active, *paused, *russian, *metrics);
    let warning = warning.as_deref();
    let accent = if active {
        egui::Color32::from_rgb(39, 203, 157)
    } else {
        egui::Color32::from_gray(121)
    };
    egui::Frame::new()
        .fill(egui::Color32::from_rgb(23, 28, 38))
        .corner_radius(egui::CornerRadius::same(13))
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let meter_width = (ui.available_width() - 231.0).max(64.0);
                draw_levels(ui, levels, accent, meter_width);
                ui.vertical(|ui| {
                    let seconds = metrics.elapsed.as_secs();
                    ui.label(
                        egui::RichText::new(format!("{:02}:{:02}", seconds / 60, seconds % 60))
                            .monospace()
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    let word_label = if russian { "слов" } else { "words" };
                    ui.small(format!("{} {word_label}", metrics.words));
                });
                let warnings = metrics.input_warnings + u32::from(metrics.dropped_chunks > 0);
                ui.vertical(|ui| {
                    let label = if warnings > 0 || warning.is_some() {
                        format!("! {language}")
                    } else {
                        language.to_string()
                    };
                    let detail = warning.unwrap_or("Voice input diagnostics");
                    ui.small(label).on_hover_text(format!(
                        "{detail} · Dropped PCM: {}",
                        metrics.dropped_chunks
                    ));
                    let delay = metrics
                        .editor_ms
                        .map_or_else(|| "–".to_owned(), |ms| format!("{ms} ms"));
                    ui.small(delay).on_hover_text(if russian {
                        "Задержка доставки в редактор, не распознавания"
                    } else {
                        "Editor delivery time, not acoustic recognition latency"
                    });
                });
                let toggle = if active { Icon::Pause } else { Icon::Play };
                if icon_button(ui, toggle, active || paused).clicked() {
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
                if icon_button(ui, Icon::Close, true).clicked() {
                    send_action(ui.ctx(), sender, Action::Stop);
                }
            });
        });
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(45));
}

#[derive(Clone, Copy)]
enum Icon {
    Pause,
    Play,
    Close,
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, enabled: bool) -> egui::Response {
    let size = egui::vec2(34.0, 34.0);
    let (rect, response) = ui.allocate_exact_size(
        size,
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let background = if response.hovered() && enabled {
        egui::Color32::from_rgb(60, 69, 82)
    } else {
        egui::Color32::from_rgb(42, 48, 60)
    };
    let color = if enabled {
        egui::Color32::WHITE
    } else {
        egui::Color32::from_gray(108)
    };
    ui.painter().rect_filled(rect.shrink(1.0), 9.0, background);
    draw_icon(ui.painter(), rect.center(), icon, color);
    response
}

fn draw_icon(painter: &egui::Painter, center: egui::Pos2, icon: Icon, color: egui::Color32) {
    let stroke = egui::Stroke::new(2.0, color);
    match icon {
        Icon::Pause => {
            for dx in [-3.0, 3.0] {
                painter.line_segment(
                    [center + egui::vec2(dx, -6.0), center + egui::vec2(dx, 6.0)],
                    stroke,
                );
            }
        }
        Icon::Play => {
            let points = vec![
                center + egui::vec2(-4.0, -6.0),
                center + egui::vec2(6.0, 0.0),
                center + egui::vec2(-4.0, 6.0),
            ];
            painter.add(egui::Shape::convex_polygon(
                points,
                color,
                egui::Stroke::NONE,
            ));
        }
        Icon::Close => {
            for direction in [1.0, -1.0] {
                painter.line_segment(
                    [
                        center + egui::vec2(-5.0, -5.0 * direction),
                        center + egui::vec2(5.0, 5.0 * direction),
                    ],
                    stroke,
                );
            }
        }
    }
}

fn send_action(ctx: &egui::Context, sender: &Sender<Action>, action: Action) {
    if sender.send(action).is_ok() {
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn draw_levels(ui: &mut egui::Ui, values: &[f32], color: egui::Color32, width: f32) {
    let (rectangle, _) = ui.allocate_exact_size(egui::vec2(width, 38.0), egui::Sense::hover());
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

#[cfg(test)]
mod tests {
    use super::position_for_monitor;
    use eframe::egui;

    #[test]
    fn osd_is_responsive_and_near_bottom_of_screen() {
        for size in [egui::vec2(640.0, 480.0), egui::vec2(1920.0, 1080.0)] {
            let (width, position) = position_for_monitor(size);
            assert!(width <= size.x);
            assert!((position.x * 2.0 + width - size.x).abs() < 1.0);
            assert!(position.y > size.y * 0.5);
            assert!(position.y + 72.0 < size.y);
        }
    }
}
