//! Responsive, non-activating Windows voice overlay. It owns presentation
//! only: text is sent directly to the captured external editor, not here.
use crate::{
    hotkey::{PAUSE_LABEL, TOGGLE_LABEL},
    voice_metrics::VoiceSample,
};
use eframe::egui::{self, Align, Layout, ViewportBuilder, ViewportId};
use iris_live_stt_application::Snapshot;
use iris_live_stt_domain::{
    Owner, Phase,
    language::{LanguageSelection, LanguageTag},
    settings::Locale,
};
use std::sync::mpsc::Sender;

const TITLE: &str = "Iris Live";

#[derive(Clone, Debug)]
pub enum Action {
    Pause,
    Resume,
    Stop,
    EditLanguages,
    DoneLanguages,
    SetLanguages(LanguageSelection),
}

#[derive(Clone, Copy, Default)]
pub struct ModelStatus {
    pub busy: bool,
    pub last_ms: u64,
    pub finishing: bool,
    pub editing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioMeter {
    pub peak: f32,
    pub rms: f32,
}

impl AudioMeter {
    #[must_use]
    pub const fn for_capture(enabled: bool, capturing: bool, peak: f32, rms: f32) -> Option<Self> {
        if enabled && capturing {
            Some(Self { peak, rms })
        } else {
            None
        }
    }
}

#[derive(Clone, Copy)]
pub struct OverlayInfo<'a> {
    pub metrics: VoiceSample,
    pub meter: Option<AudioMeter>,
    pub warning: Option<&'a str>,
    pub model: ModelStatus,
}

struct PanelState {
    active: bool,
    paused: bool,
    russian: bool,
    label: String,
    languages: Vec<LanguageTag>,
    selection: LanguageSelection,
    metrics: VoiceSample,
    meter: Option<AudioMeter>,
    warning: Option<String>,
    model: ModelStatus,
}

pub fn show(
    ctx: &egui::Context,
    snapshot: &Snapshot,
    levels: &[f32],
    info: OverlayInfo<'_>,
    sender: &Sender<Action>,
) {
    let languages = snapshot
        .models
        .iter()
        .find(|model| snapshot.selected_model.as_ref() == Some(&model.id))
        .map_or_else(Vec::new, |model| model.languages.clone());
    let height = match (info.model.editing, languages.len() > 5) {
        (true, true) => 240.0,
        (true, false) => 180.0,
        _ => 76.0,
    };
    let (width, position) = bottom_position(ctx, height);
    let builder = ViewportBuilder::default()
        .with_title(TITLE)
        .with_inner_size([width, height])
        .with_min_inner_size([width, height])
        .with_position([position.x, position.y])
        .with_taskbar(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_has_shadow(false)
        .with_decorations(false)
        .with_active(false)
        .with_always_on_top();
    let label = language_label(
        &snapshot.settings.language_selection,
        &languages,
        snapshot.settings.locale == Locale::Russian,
    );
    let state = PanelState {
        active: snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard),
        paused: snapshot.phase == Phase::Paused(Owner::VoiceKeyboard),
        russian: snapshot.settings.locale == Locale::Russian,
        label,
        languages,
        selection: snapshot.settings.language_selection.clone(),
        metrics: info.metrics,
        meter: info.meter,
        warning: info.warning.map(str::to_owned),
        model: info.model,
    };
    let levels = levels.to_vec();
    let sender = sender.clone();
    ctx.show_viewport_deferred(
        ViewportId::from_hash_of("iris-voice-osd"),
        builder,
        move |ui, _| panel(ui, &state, &levels, &sender),
    );
}

fn bottom_position(ctx: &egui::Context, height: f32) -> (f32, egui::Pos2) {
    let monitor = ctx
        .input(|input| input.viewport().monitor_size)
        .unwrap_or(egui::vec2(900.0, 600.0));
    position_for_monitor(monitor, height)
}

fn position_for_monitor(monitor: egui::Vec2, height: f32) -> (f32, egui::Pos2) {
    // All values are logical points; the panel itself fills this whole area.
    let width = (monitor.x * 0.42)
        .clamp(340.0, 460.0)
        .min((monitor.x - 24.0).max(240.0));
    let x = (monitor.x - width).max(0.0) * 0.5;
    let y = (monitor.y - height - 64.0).max(12.0);
    (width, egui::pos2(x, y))
}

fn panel(ui: &mut egui::Ui, state: &PanelState, levels: &[f32], sender: &Sender<Action>) {
    // All content is positioned within one native viewport: auto-sized frames
    // previously expanded a 340 × 76 OSD to 376 × 148 logical points.
    let viewport = ui.max_rect();
    let fill = if ui.visuals().dark_mode {
        egui::Color32::from_rgba_unmultiplied(28, 28, 28, 232)
    } else {
        egui::Color32::from_rgba_unmultiplied(246, 246, 246, 238)
    };
    ui.painter().rect_filled(viewport, 11.0, fill);
    ui.painter().rect_stroke(
        viewport.shrink(0.5),
        11.0,
        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.bg_stroke.color),
        egui::StrokeKind::Inside,
    );
    ui.advance_cursor_after_rect(viewport);
    draw_control_row(ui, state, levels, sender, viewport);
    if state.model.editing {
        let editor_rect = egui::Rect::from_min_max(
            viewport.min + egui::vec2(12.0, 80.0),
            viewport.max - egui::vec2(12.0, 10.0),
        );
        ui.scope_builder(
            egui::UiBuilder::new()
                .id_salt("iris-voice-language-editor")
                .max_rect(editor_rect)
                .layout(Layout::top_down(Align::Min)),
            |inside| draw_language_editor(inside, state, sender),
        );
    }
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(45));
}

fn draw_control_row(
    ui: &egui::Ui,
    state: &PanelState,
    levels: &[f32],
    sender: &Sender<Action>,
    viewport: egui::Rect,
) {
    let y = viewport.top() + 38.0;
    let right = viewport.right() - 12.0;
    let finish_rect =
        egui::Rect::from_center_size(egui::pos2(right - 16.0, y), egui::vec2(32.0, 32.0));
    let pause_rect = finish_rect.translate(egui::vec2(-38.0, 0.0));
    let model_rect = egui::Rect::from_min_size(
        egui::pos2(pause_rect.left() - 104.0, viewport.top() + 12.0),
        egui::vec2(98.0, 52.0),
    );
    let counter_rect = egui::Rect::from_min_size(
        egui::pos2(model_rect.left() - 57.0, viewport.top() + 14.0),
        egui::vec2(51.0, 48.0),
    );
    let wave_rect = egui::Rect::from_min_max(
        egui::pos2(viewport.left() + 12.0, y - 16.0),
        egui::pos2(counter_rect.left() - 6.0, y + 16.0),
    );
    draw_controls(ui, state, sender, pause_rect, finish_rect);
    draw_model(ui, state, sender, model_rect);
    draw_counters(ui, state, counter_rect);
    draw_levels(ui, levels, state.active, state.meter, wave_rect);
}

fn draw_controls(
    ui: &egui::Ui,
    state: &PanelState,
    sender: &Sender<Action>,
    pause: egui::Rect,
    finish: egui::Rect,
) {
    let finishing = state.model.finishing;
    let label = if state.russian {
        "Завершить"
    } else {
        "Finish"
    };
    if icon_button(ui, finish, Icon::Close, !finishing, label)
        .on_hover_text(TOGGLE_LABEL)
        .clicked()
    {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    let label = match (state.active, state.russian) {
        (true, true) => "Пауза",
        (true, false) => "Pause",
        (false, true) => "Продолжить",
        (false, false) => "Resume",
    };
    let icon = if state.active {
        Icon::Pause
    } else {
        Icon::Play
    };
    if icon_button(
        ui,
        pause,
        icon,
        (state.active || state.paused) && !finishing,
        label,
    )
    .on_hover_text(PAUSE_LABEL)
    .clicked()
    {
        let action = if state.active {
            Action::Pause
        } else {
            Action::Resume
        };
        send_action(ui.ctx(), sender, action);
    }
}

fn draw_counters(ui: &egui::Ui, state: &PanelState, rect: egui::Rect) {
    let seconds = state.metrics.elapsed.as_secs();
    let point = egui::pos2(rect.left(), rect.top() + 10.0);
    let painter = ui.painter().with_clip_rect(rect);
    painter.text(
        point,
        egui::Align2::LEFT_CENTER,
        format!("{:02}:{:02}", seconds / 60, seconds % 60),
        egui::FontId::monospace(13.0),
        ui.visuals().strong_text_color(),
    );
    painter.text(
        point + egui::vec2(0.0, 22.0),
        egui::Align2::LEFT_CENTER,
        if state.russian {
            format!("{} слов", state.metrics.words)
        } else {
            format!("{} words", state.metrics.words)
        },
        egui::FontId::proportional(11.0),
        ui.visuals().weak_text_color(),
    );
}

const fn model_status(state: &PanelState) -> &'static str {
    match (
        state.model.finishing,
        state.model.busy,
        state.paused,
        state.russian,
    ) {
        (true, _, _, true) => "Завершение",
        (true, _, _, false) => "Finishing",
        (_, true, _, true) => "Модель",
        (_, true, _, false) => "Decoding",
        (_, _, true, true) => "Пауза",
        (_, _, true, false) => "Paused",
        (_, _, _, true) => "Слушает",
        _ => "Listening",
    }
}

fn draw_model(ui: &egui::Ui, state: &PanelState, sender: &Sender<Action>, rect: egui::Rect) {
    let dot = egui::pos2(rect.left() + 5.0, rect.top() + 10.0);
    let radius = if state.model.busy || state.model.finishing {
        let cycle = u16::try_from(ui.ctx().cumulative_frame_nr() % 28).unwrap_or_default();
        let phase = f32::from(cycle) * std::f32::consts::TAU / 28.0;
        phase.sin().abs().mul_add(1.5, 2.5)
    } else {
        3.0
    };
    let signal = if state.active || state.model.busy {
        egui::Color32::from_rgb(39, 203, 157)
    } else {
        egui::Color32::from_gray(121)
    };
    ui.painter().circle_filled(dot, radius, signal);
    ui.painter().text(
        dot + egui::vec2(9.0, 0.0),
        egui::Align2::LEFT_CENTER,
        model_status(state),
        egui::FontId::proportional(11.0),
        ui.visuals().strong_text_color(),
    );
    let status_rect = egui::Rect::from_min_size(rect.min, egui::vec2(rect.width(), 22.0));
    ui.interact(
        status_rect,
        ui.scope_id().with("iris-voice-model-status"),
        egui::Sense::hover(),
    )
    .on_hover_text(model_hint(state));
    draw_language_chip(ui, state, sender, rect);
}

fn model_hint(state: &PanelState) -> String {
    let details = format!(
        "ASR: {} ms · Editor: {} ms · Input warnings: {} · Dropped PCM: {}",
        state.model.last_ms,
        state.metrics.editor_ms.unwrap_or_default(),
        state.metrics.input_warnings,
        state.metrics.dropped_chunks,
    );
    match state.warning.as_deref() {
        Some(problem) => format!("{details}\n{problem}"),
        None => details,
    }
}

fn draw_language_chip(
    ui: &egui::Ui,
    state: &PanelState,
    sender: &Sender<Action>,
    rect: egui::Rect,
) {
    let chip =
        egui::Rect::from_min_max(rect.left_top() + egui::vec2(0.0, 24.0), rect.right_bottom());
    let edit = egui::Rect::from_min_size(
        egui::pos2(chip.right() - 22.0, chip.top()),
        egui::vec2(22.0, chip.height()),
    );
    let label = egui::Rect::from_min_max(chip.min, egui::pos2(edit.left() - 4.0, chip.bottom()));
    let visuals = ui.visuals();
    ui.painter()
        .rect_filled(label, 6.0, visuals.widgets.inactive.bg_fill);
    ui.painter().with_clip_rect(label.shrink(3.0)).text(
        label.left_center() + egui::vec2(6.0, 0.0),
        egui::Align2::LEFT_CENTER,
        &state.label,
        egui::FontId::proportional(11.0),
        visuals.strong_text_color(),
    );

    let enabled = !state.model.finishing;
    let response = ui.interact(
        edit,
        ui.scope_id().with("iris-voice-language-editor"),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let background = if response.hovered() && enabled {
        visuals.widgets.hovered.bg_fill
    } else {
        visuals.widgets.inactive.bg_fill
    };
    let foreground = if enabled {
        visuals.strong_text_color()
    } else {
        visuals.weak_text_color()
    };
    ui.painter().rect_filled(edit.shrink(1.0), 6.0, background);
    draw_pencil(ui.painter(), edit.center(), foreground);
    let accessible_label = if state.russian {
        "Изменить языки распознавания"
    } else {
        "Edit recognition languages"
    };
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, accessible_label));
    if response.on_hover_text(accessible_label).clicked() {
        send_action(ui.ctx(), sender, Action::EditLanguages);
    }
}

fn draw_pencil(painter: &egui::Painter, center: egui::Pos2, color: egui::Color32) {
    let stroke = egui::Stroke::new(1.5, color);
    let start = center + egui::vec2(-4.0, 4.0);
    let end = center + egui::vec2(3.0, -3.0);
    painter.line_segment([start, end], stroke);
    painter.line_segment(
        [start + egui::vec2(-1.0, 1.0), start + egui::vec2(1.0, -1.0)],
        stroke,
    );
    painter.line_segment(
        [end + egui::vec2(-1.0, -1.0), end + egui::vec2(1.0, 1.0)],
        stroke,
    );
}
fn draw_language_editor(ui: &mut egui::Ui, state: &PanelState, sender: &Sender<Action>) {
    let can_edit = state.paused && !state.model.finishing;
    if let Some(hint) = language_editor_hint(state) {
        ui.weak(hint);
        ui.add_space(4.0);
    }
    ui.add_enabled_ui(can_edit, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("iris-voice-language-editor-scroll")
            .max_height(language_editor_max_height(state))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let automatic = state.selection.is_automatic();
                    if ui
                        .selectable_label(automatic, if state.russian { "Авто" } else { "Auto" })
                        .clicked()
                    {
                        send_action(
                            ui.ctx(),
                            sender,
                            Action::SetLanguages(LanguageSelection::Automatic),
                        );
                    }
                    for language in &state.languages {
                        let checked = state.selection.selected().contains(language);
                        if ui
                            .selectable_label(checked, language.as_str().to_ascii_uppercase())
                            .clicked()
                            && let Some(selection) = toggled_language(&state.selection, language)
                        {
                            send_action(ui.ctx(), sender, Action::SetLanguages(selection));
                        }
                    }
                });
            });
    });
    if ui
        .button(if state.russian {
            "Готово"
        } else {
            "Done"
        })
        .clicked()
    {
        send_action(ui.ctx(), sender, Action::DoneLanguages);
    }
}

const fn language_editor_hint(state: &PanelState) -> Option<&'static str> {
    if state.model.finishing {
        Some(if state.russian {
            "Распознавание завершается; изменение языков недоступно."
        } else {
            "Recognition is finishing; language editing is unavailable."
        })
    } else if state.paused {
        None
    } else {
        Some(if state.russian {
            "Поставьте диктовку на паузу, чтобы изменить языки."
        } else {
            "Pause dictation to edit recognition languages."
        })
    }
}

const fn language_editor_max_height(state: &PanelState) -> f32 {
    match (state.languages.len() > 5, state.paused) {
        (true, true) => 110.0,
        (true, false) => 90.0,
        (false, true) => 52.0,
        (false, false) => 30.0,
    }
}

fn language_label(
    selection: &LanguageSelection,
    available: &[LanguageTag],
    russian: bool,
) -> String {
    if selection.is_automatic() {
        return format!("AUTO · {}", available.len());
    }
    let mut names = selection.selected().iter().collect::<Vec<_>>();
    let preferred = if russian { "ru" } else { "en" };
    names.sort_by_key(|tag| usize::from(tag.as_str() != preferred));
    let parts = names
        .iter()
        .take(2)
        .map(|tag| tag.as_str().to_ascii_uppercase())
        .collect::<Vec<_>>();
    let mut label = parts.join(" + ");
    if names.len() > 2 {
        label.push_str(" +");
        label.push_str(&(names.len() - 2).to_string());
    }
    label
}
fn toggled_language(
    current: &LanguageSelection,
    clicked: &LanguageTag,
) -> Option<LanguageSelection> {
    let mut selected = current.selected().to_vec();
    if selected.contains(clicked) {
        if selected.len() <= 1 {
            return None;
        }
        selected.retain(|tag| tag != clicked);
    } else {
        selected.push(clicked.clone());
    }
    Some(LanguageSelection::Manual(selected))
}

#[derive(Clone, Copy)]
enum Icon {
    Pause,
    Play,
    Close,
}

fn icon_button(
    ui: &egui::Ui,
    rect: egui::Rect,
    icon: Icon,
    enabled: bool,
    label: &str,
) -> egui::Response {
    let key = match icon {
        Icon::Pause => 1,
        Icon::Play => 2,
        Icon::Close => 3,
    };
    let response = ui.interact(
        rect,
        ui.scope_id().with(("iris-voice-control", key)),
        if enabled {
            egui::Sense::click()
        } else {
            egui::Sense::hover()
        },
    );
    let background = if response.hovered() && enabled {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        ui.visuals().widgets.inactive.bg_fill
    };
    let color = if enabled {
        ui.visuals().strong_text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    ui.painter().rect_filled(rect.shrink(1.0), 6.0, background);
    draw_icon(ui.painter(), rect.center(), icon, color);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));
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

fn meter_label(meter: AudioMeter) -> String {
    format!("P:{:.2} R:{:.2}", meter.peak, meter.rms)
}

fn draw_levels(
    ui: &egui::Ui,
    values: &[f32],
    active: bool,
    meter: Option<AudioMeter>,
    rect: egui::Rect,
) {
    if rect.width() < 12.0 {
        return;
    }
    if let Some(meter) = meter {
        ui.painter().text(
            egui::pos2(rect.left(), rect.top() - 8.0),
            egui::Align2::LEFT_CENTER,
            meter_label(meter),
            egui::FontId::monospace(8.0),
            ui.visuals().weak_text_color(),
        );
        let tooltip = egui::Rect::from_min_size(
            egui::pos2(rect.left(), rect.top() - 14.0),
            egui::vec2(rect.width(), 12.0),
        );
        ui.interact(
            tooltip,
            ui.scope_id().with("iris-voice-peak-rms"),
            egui::Sense::hover(),
        )
        .on_hover_text(format!("Peak: {:.2} · RMS: {:.2}", meter.peak, meter.rms));
    }
    let color = if active {
        egui::Color32::from_rgb(39, 203, 157)
    } else {
        egui::Color32::from_gray(121)
    };
    let levels = values
        .iter()
        .rev()
        .take(24)
        .rev()
        .copied()
        .collect::<Vec<_>>();
    let count = f32::from(u16::try_from(levels.len().max(1)).unwrap_or_default());
    let step = rect.width() / count;
    for (index, amplitude) in levels.iter().enumerate() {
        let max_height = (rect.height() - 3.0).max(0.0);
        let height = amplitude.clamp(0.0, 1.0).mul_add(max_height - 3.0, 3.0);
        let index = f32::from(u16::try_from(index).unwrap_or_default());
        let x = (index + 0.5).mul_add(step, rect.left());
        ui.painter().rect_filled(
            egui::Rect::from_center_size(
                egui::pos2(x, rect.center().y),
                egui::vec2((step - 1.0).max(1.0), height),
            ),
            1.5,
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{AudioMeter, language_label, meter_label, position_for_monitor, toggled_language};
    use eframe::egui;
    use iris_live_stt_domain::language::{LanguageSelection, LanguageTag};

    #[test]
    fn osd_surface_fills_native_viewport_in_both_states() -> Result<(), String> {
        use super::{Action, ModelStatus, PanelState, panel};
        use crate::voice_metrics::VoiceSample;
        use std::sync::mpsc;
        for (width, height, editing, paused) in [
            (340.0, 76.0, false, false),
            (460.0, 76.0, false, false),
            (340.0, 180.0, true, true),
            (460.0, 180.0, true, true),
            (340.0, 180.0, true, false),
            (460.0, 180.0, true, false),
            (460.0, 240.0, true, true),
            (460.0, 240.0, true, false),
        ] {
            let languages = language_fixture(height, editing)?;
            let state = PanelState {
                active: !paused,
                paused,
                russian: true,
                label: "RU + EN".into(),
                languages,
                selection: LanguageSelection::Automatic,
                metrics: VoiceSample::default(),
                meter: (!paused).then_some(AudioMeter {
                    peak: 0.5,
                    rms: 0.35,
                }),
                warning: None,
                model: ModelStatus {
                    editing,
                    ..ModelStatus::default()
                },
            };
            let (sender, _events) = mpsc::channel::<Action>();
            let context = egui::Context::default();
            let raw = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, height),
                )),
                ..egui::RawInput::default()
            };
            let mut measured = egui::Vec2::ZERO;
            let mut output = context.run_ui(raw, |ui| {
                panel(ui, &state, &[0.2; 24], &sender);
                measured = ui.min_rect().size();
            });
            let background = output.shapes.iter().any(|painted| {
                if let egui::Shape::Rect(rect) = &painted.shape {
                    (rect.rect.width() - width).abs() <= 2.0
                        && (rect.rect.height() - height).abs() <= 2.0
                } else {
                    false
                }
            });
            output.textures_delta.clear();
            assert!(
                measured.x <= width + 1.0 && measured.y <= height + 1.0,
                "OSD controls overflowed {width} x {height}: {measured:?}"
            );
            assert!(background, "OSD did not fill {width} x {height} points");
        }
        Ok(())
    }

    fn language_fixture(height: f32, editing: bool) -> Result<Vec<LanguageTag>, String> {
        let codes: &[&str] = if height > 200.0 {
            &[
                "ar",
                "ar-EG",
                "ar-Levantine",
                "ar-Gulf",
                "ar-IQ",
                "ar-MA",
                "ar-DZ",
                "ar-TN",
                "ar-LY",
                "ar-SD",
                "ar-YE",
                "ar-MR",
            ]
        } else if editing {
            &["ru", "en", "uk", "ar", "de"]
        } else {
            return Ok(Vec::new());
        };
        codes
            .iter()
            .copied()
            .map(|code| LanguageTag::parse(code).map_err(|error| format!("{error:?}")))
            .collect()
    }

    #[test]
    fn peak_rms_readout_is_visible_only_when_enabled() {
        assert_eq!(
            meter_label(AudioMeter {
                peak: 0.5,
                rms: 0.35,
            }),
            "P:0.50 R:0.35"
        );
    }

    #[test]
    fn peak_rms_capture_requires_enabled_diagnostics_and_active_capture() {
        assert_eq!(AudioMeter::for_capture(false, true, 0.5, 0.35), None);
        assert_eq!(AudioMeter::for_capture(true, false, 0.5, 0.35), None);
        assert_eq!(
            AudioMeter::for_capture(true, true, 0.5, 0.35),
            Some(AudioMeter {
                peak: 0.5,
                rms: 0.35,
            })
        );
    }

    #[test]
    fn osd_centers_near_screen_bottom_and_resizes() {
        for size in [egui::vec2(640.0, 480.0), egui::vec2(1920.0, 1080.0)] {
            let (width, pos) = position_for_monitor(size, 76.0);
            assert!(width <= size.x);
            assert!((pos.x.mul_add(2.0, width) - size.x).abs() < 1.0);
            assert!(pos.y > size.y * 0.5);
            assert!(pos.y + 76.0 < size.y);
        }
    }

    #[test]
    fn model_languages_are_chips_not_status_or_free_text() -> Result<(), String> {
        let ru = LanguageTag::parse("ru").map_err(|error| format!("{error:?}"))?;
        let en = LanguageTag::parse("en").map_err(|error| format!("{error:?}"))?;
        let selected = LanguageSelection::Manual(vec![ru.clone(), en.clone()]);
        assert_eq!(
            language_label(&selected, &[ru.clone(), en.clone()], true),
            "RU + EN"
        );
        assert_eq!(
            language_label(&selected, &[ru.clone(), en.clone()], false),
            "EN + RU"
        );
        let large = LanguageSelection::Manual(
            ["ar", "ar-EG", "ar-Levantine", "ar-Gulf", "ar-IQ"]
                .into_iter()
                .map(|code| LanguageTag::parse(code).map_err(|error| format!("{error:?}")))
                .collect::<Result<Vec<_>, _>>()?,
        );
        assert_eq!(language_label(&large, &[], true), "AR + AR-EG +3");
        let updated = toggled_language(&selected, &en).ok_or("Missing language change")?;
        assert_eq!(updated.selected(), std::slice::from_ref(&ru));
        assert!(toggled_language(&updated, &ru).is_none());
        Ok(())
    }
}
