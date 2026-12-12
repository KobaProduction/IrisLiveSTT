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

#[derive(Clone, Copy)]
pub struct OverlayInfo<'a> {
    pub metrics: VoiceSample,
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
        (true, true) => 220.0,
        (true, false) => 150.0,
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
    let label = language_label(&snapshot.settings.language_selection, &languages);
    let state = PanelState {
        active: snapshot.phase == Phase::Capturing(Owner::VoiceKeyboard),
        paused: snapshot.phase == Phase::Paused(Owner::VoiceKeyboard),
        russian: snapshot.settings.locale == Locale::Russian,
        label,
        languages,
        selection: snapshot.settings.language_selection.clone(),
        metrics: info.metrics,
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
    let full_width = ui.available_width();
    let full_height = ui.available_height();
    let fill = if ui.visuals().dark_mode {
        egui::Color32::from_rgba_unmultiplied(28, 28, 28, 232)
    } else {
        egui::Color32::from_rgba_unmultiplied(246, 246, 246, 238)
    };
    let border = ui.visuals().widgets.noninteractive.bg_stroke.color;
    egui::Frame::new()
        .fill(fill)
        .stroke(egui::Stroke::new(1.0, border))
        .corner_radius(egui::CornerRadius::same(11))
        .inner_margin(egui::Margin::same(9))
        .show(ui, |ui| {
            // A Frame otherwise shrinks to the children, leaving an opaque
            // empty strip in the independent native OSD window (observed).
            ui.set_min_width((full_width - 18.0).max(0.0));
            ui.set_min_height((full_height - 18.0).max(0.0));
            draw_control_row(ui, state, levels, sender);
            if state.model.editing {
                ui.add_space(6.0);
                ui.separator();
                draw_language_editor(ui, state, sender);
            }
        });
    if ui.ctx().input(|input| input.viewport().close_requested()) {
        send_action(ui.ctx(), sender, Action::Stop);
    }
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(45));
}

fn draw_control_row(
    ui: &mut egui::Ui,
    state: &PanelState,
    levels: &[f32],
    sender: &Sender<Action>,
) {
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let finish = state.model.finishing;
        if icon_button(
            ui,
            Icon::Close,
            !finish,
            if state.russian {
                "Завершить"
            } else {
                "Finish"
            },
        )
        .on_hover_text(TOGGLE_LABEL)
        .clicked()
        {
            send_action(ui.ctx(), sender, Action::Stop);
        }
        let pause_label = if state.active {
            if state.russian { "Пауза" } else { "Pause" }
        } else if state.russian {
            "Продолжить"
        } else {
            "Resume"
        };
        if icon_button(
            ui,
            if state.active {
                Icon::Pause
            } else {
                Icon::Play
            },
            (state.active || state.paused) && !finish,
            pause_label,
        )
        .on_hover_text(PAUSE_LABEL)
        .clicked()
        {
            send_action(
                ui.ctx(),
                sender,
                if state.active {
                    Action::Pause
                } else {
                    Action::Resume
                },
            );
        }
        draw_model(ui, state, sender);
        draw_counters(ui, state);
        let meter_width = ui.available_width().max(20.0);
        let accent = if state.active {
            egui::Color32::from_rgb(39, 203, 157)
        } else {
            egui::Color32::from_gray(121)
        };
        draw_levels(ui, levels, accent, meter_width);
    });
}

fn draw_counters(ui: &mut egui::Ui, state: &PanelState) {
    ui.vertical(|ui| {
        let seconds = state.metrics.elapsed.as_secs();
        ui.label(
            egui::RichText::new(format!("{:02}:{:02}", seconds / 60, seconds % 60))
                .monospace()
                .strong()
                .color(ui.visuals().strong_text_color()),
        );
        ui.small(if state.russian {
            format!("{} слов", state.metrics.words)
        } else {
            format!("{} words", state.metrics.words)
        });
    });
}

fn draw_model(ui: &mut egui::Ui, state: &PanelState, sender: &Sender<Action>) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.horizontal(|row| {
            row.spacing_mut().item_spacing.x = 3.0;
            if state.model.busy || state.model.finishing {
                row.add(egui::Spinner::new().size(13.0));
            } else {
                let signal = if state.active {
                    egui::Color32::from_rgb(39, 203, 157)
                } else {
                    egui::Color32::from_gray(121)
                };
                row.colored_label(signal, "●");
            }
            let status = match (state.model.finishing, state.model.busy, state.paused) {
                (true, _, _) => {
                    if state.russian {
                        "Готово..."
                    } else {
                        "Finishing"
                    }
                }
                (_, true, _) => {
                    if state.russian {
                        "Модель"
                    } else {
                        "Decoding"
                    }
                }
                (_, _, true) => {
                    if state.russian {
                        "Пауза"
                    } else {
                        "Paused"
                    }
                }
                _ => {
                    if state.russian {
                        "Слушает"
                    } else {
                        "Listening"
                    }
                }
            };
            let hint = format!(
                "ASR: {} ms · Editor: {} ms · Input warnings: {} · Dropped PCM: {}",
                state.model.last_ms,
                state.metrics.editor_ms.unwrap_or_default(),
                state.metrics.input_warnings,
                state.metrics.dropped_chunks,
            );
            let hint = match state.warning.as_deref() {
                Some(problem) => format!("{hint}\n{problem}"),
                None => hint,
            };
            row.small(status).on_hover_text(hint);
        });
        let languages =
            egui::Button::new(egui::RichText::new(format!("{} ✎", state.label)).small())
                .frame_when_inactive(false)
                .corner_radius(6.0);
        if ui
            .add_enabled(!state.model.finishing, languages)
            .on_hover_text(if state.russian {
                "Изменить языки модели"
            } else {
                "Edit model languages"
            })
            .clicked()
        {
            send_action(ui.ctx(), sender, Action::EditLanguages);
        }
    });
}

fn draw_language_editor(ui: &mut egui::Ui, state: &PanelState, sender: &Sender<Action>) {
    ui.add_enabled_ui(state.paused && !state.model.finishing, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("iris-voice-language-editor-scroll")
            .max_height(if state.languages.len() > 5 {
                110.0
            } else {
                52.0
            })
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

fn language_label(selection: &LanguageSelection, available: &[LanguageTag]) -> String {
    let names = if selection.is_automatic() {
        available
    } else {
        selection.selected()
    };
    if selection.is_automatic() {
        return format!("AUTO · {}", available.len());
    }
    let mut parts = names
        .iter()
        .take(2)
        .map(|tag| tag.as_str().to_ascii_uppercase())
        .collect::<Vec<_>>();
    if names.len() > 2 {
        parts.push(format!("+{}", names.len() - 2));
    }
    parts.join(" · ")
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

fn icon_button(ui: &mut egui::Ui, icon: Icon, enabled: bool, label: &str) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(
        egui::vec2(32.0, 32.0),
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

fn draw_levels(ui: &mut egui::Ui, values: &[f32], color: egui::Color32, width: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 36.0), egui::Sense::hover());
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
        let height = amplitude.clamp(0.0, 1.0).mul_add(30.0, 3.0);
        let index = f32::from(u16::try_from(index).unwrap_or_default());
        let x = index.mul_add(step, rect.left());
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
    use super::{language_label, position_for_monitor, toggled_language};
    use eframe::egui;
    use iris_live_stt_domain::language::{LanguageSelection, LanguageTag};

    #[test]
    fn osd_surface_fills_native_viewport_in_both_states() -> Result<(), String> {
        use super::{Action, ModelStatus, PanelState, panel};
        use crate::voice_metrics::VoiceSample;
        use iris_live_stt_domain::language::LanguageSelection;
        use std::sync::mpsc;
        for (width, height, editing) in [
            (340.0, 76.0, false),
            (460.0, 76.0, false),
            (340.0, 150.0, true),
            (460.0, 150.0, true),
            (460.0, 220.0, true),
        ] {
            let languages = if height > 200.0 {
                [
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
                .into_iter()
                .map(|code| LanguageTag::parse(code).map_err(|error| format!("{error:?}")))
                .collect::<Result<Vec<_>, _>>()?
            } else {
                Vec::new()
            };
            let state = PanelState {
                active: !editing,
                paused: editing,
                russian: true,
                label: "EN · RU".into(),
                languages,
                selection: LanguageSelection::Automatic,
                metrics: VoiceSample::default(),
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
            assert!(
                measured.x <= width + 1.0 && measured.y <= height + 1.0,
                "OSD controls overflowed {width} x {height}: {measured:?}"
            );
            let background = output.shapes.iter().any(|painted| {
                if let egui::Shape::Rect(rect) = &painted.shape {
                    (rect.rect.width() - width).abs() <= 2.0
                        && (rect.rect.height() - height).abs() <= 2.0
                } else {
                    false
                }
            });
            assert!(background, "OSD did not fill {width} x {height} points");
            output.textures_delta.clear();
        }
        Ok(())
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
            language_label(&selected, &[ru.clone(), en.clone()]),
            "RU · EN"
        );
        let large = LanguageSelection::Manual(
            ["ar", "ar-EG", "ar-Levantine", "ar-Gulf", "ar-IQ"]
                .into_iter()
                .map(|code| LanguageTag::parse(code).map_err(|error| format!("{error:?}")))
                .collect::<Result<Vec<_>, _>>()?,
        );
        assert_eq!(language_label(&large, &[]), "AR · AR-EG · +3");
        let updated = toggled_language(&selected, &en).ok_or("Missing language change")?;
        assert_eq!(updated.selected(), std::slice::from_ref(&ru));
        assert!(toggled_language(&updated, &ru).is_none());
        Ok(())
    }
}
