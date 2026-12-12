//! Koba PC Manager-style Windows caption using safe egui viewport commands.
//! The resident Iris process owns lifetime; Close is handled by `DesktopApp`
//! and hides the main window while leaving the tray/dictation hotkey active.
use eframe::egui::{
    self, Align, Align2, CursorIcon, FontId, Layout, Rect, ResizeDirection, Sense, Ui,
    ViewportCommand,
};
use iris_live_stt_domain::settings::Locale;

pub fn caption(ui: &mut Ui, locale: Locale, compact_navigation: impl FnOnce(&mut Ui)) {
    egui::Panel::top("iris-window-caption")
        .frame(
            egui::Frame::new()
                .fill(ui.visuals().panel_fill)
                .inner_margin(egui::Margin {
                    left: 16,
                    right: 4,
                    top: 3,
                    bottom: 3,
                }),
        )
        .show(ui, |ui| {
            let maximized = ui.input(|input| input.viewport().maximized == Some(true));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let close = if locale == Locale::Russian {
                    "Закрыть"
                } else {
                    "Close"
                };
                if caption_button(ui, CaptionButton::Close, close) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Close);
                }
                let (button, label) = if maximized {
                    (
                        CaptionButton::Restore,
                        if locale == Locale::Russian {
                            "Восстановить"
                        } else {
                            "Restore"
                        },
                    )
                } else {
                    (
                        CaptionButton::Maximize,
                        if locale == Locale::Russian {
                            "Развернуть"
                        } else {
                            "Maximize"
                        },
                    )
                };
                if caption_button(ui, button, label) {
                    ui.ctx()
                        .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                }
                let minimize = if locale == Locale::Russian {
                    "Свернуть"
                } else {
                    "Minimize"
                };
                if caption_button(ui, CaptionButton::Minimize, minimize) {
                    ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
                }
                compact_navigation(ui);
                let (rect, drag) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 32.0),
                    Sense::click_and_drag(),
                );
                ui.painter().text(
                    rect.left_center(),
                    Align2::LEFT_CENTER,
                    "Iris Live",
                    FontId::proportional(14.0),
                    ui.visuals().strong_text_color(),
                );
                if drag.double_clicked() {
                    ui.ctx()
                        .send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if drag.drag_started() {
                    ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
                }
            });
        });
}

/// No Win32 subclassing or unsafe allowed by the Iris architecture. Winit's
/// `BeginResize` handles the native OS drag after an egui hit test on each edge.
pub fn resize_edges(ui: &Ui) {
    if ui.input(|input| input.viewport().maximized == Some(true)) {
        return;
    }
    let viewport = ui.ctx().content_rect();
    if viewport.width() < 60.0 || viewport.height() < 60.0 {
        return;
    }
    let directions = [
        ResizeDirection::NorthWest,
        ResizeDirection::NorthEast,
        ResizeDirection::SouthWest,
        ResizeDirection::SouthEast,
        ResizeDirection::North,
        ResizeDirection::South,
        ResizeDirection::West,
        ResizeDirection::East,
    ];
    for (index, direction) in directions.into_iter().enumerate() {
        let bounds = resize_region(viewport, direction);
        let cursor = resize_cursor(direction);
        let response = ui
            .interact(
                bounds,
                ui.scope_id().with(("iris-window-resize", index)),
                Sense::click_and_drag(),
            )
            .on_hover_cursor(cursor);
        if response.drag_started() {
            ui.ctx()
                .send_viewport_cmd(ViewportCommand::BeginResize(direction));
        }
    }
}

fn resize_region(viewport: Rect, direction: ResizeDirection) -> Rect {
    let edge = 6.0;
    let corner = 12.0;
    match direction {
        ResizeDirection::NorthWest => {
            Rect::from_min_size(viewport.left_top(), egui::vec2(corner, corner))
        }
        ResizeDirection::NorthEast => Rect::from_min_size(
            viewport.right_top() - egui::vec2(corner, 0.0),
            egui::vec2(corner, corner),
        ),
        ResizeDirection::SouthWest => Rect::from_min_size(
            viewport.left_bottom() - egui::vec2(0.0, corner),
            egui::vec2(corner, corner),
        ),
        ResizeDirection::SouthEast => Rect::from_min_size(
            viewport.right_bottom() - egui::vec2(corner, corner),
            egui::vec2(corner, corner),
        ),
        ResizeDirection::North => Rect::from_min_max(
            viewport.left_top() + egui::vec2(corner, 0.0),
            viewport.right_top() + egui::vec2(-corner, edge),
        ),
        ResizeDirection::South => Rect::from_min_max(
            viewport.left_bottom() + egui::vec2(corner, -edge),
            viewport.right_bottom() + egui::vec2(-corner, 0.0),
        ),
        ResizeDirection::West => Rect::from_min_max(
            viewport.left_top() + egui::vec2(0.0, corner),
            viewport.left_bottom() + egui::vec2(edge, -corner),
        ),
        ResizeDirection::East => Rect::from_min_max(
            viewport.right_top() + egui::vec2(-edge, corner),
            viewport.right_bottom() + egui::vec2(0.0, -corner),
        ),
    }
}

const fn resize_cursor(direction: ResizeDirection) -> CursorIcon {
    match direction {
        ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::ResizeNwSe,
        ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::ResizeNeSw,
        ResizeDirection::North | ResizeDirection::South => CursorIcon::ResizeVertical,
        ResizeDirection::East | ResizeDirection::West => CursorIcon::ResizeHorizontal,
    }
}

#[derive(Clone, Copy)]
enum CaptionButton {
    Minimize,
    Maximize,
    Restore,
    Close,
}

fn caption_button(ui: &mut Ui, button: CaptionButton, label: &str) -> bool {
    let response = ui.add_sized(
        [38.0, 30.0],
        egui::Button::new("").frame_when_inactive(false),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    let color = ui.style().interact(&response).fg_stroke.color;
    let stroke = egui::Stroke::new(1.15, color);
    let center = response.rect.center();
    let bounds = Rect::from_center_size(center, egui::vec2(9.0, 9.0));
    let painter = ui.painter();
    match button {
        CaptionButton::Minimize => {
            painter.hline(bounds.x_range(), center.y + 3.0, stroke);
        }
        CaptionButton::Maximize => {
            painter.rect_stroke(bounds, 0, stroke, egui::StrokeKind::Inside);
        }
        CaptionButton::Restore => {
            let front = bounds.translate(egui::vec2(-1.5, 1.5));
            let back = bounds.translate(egui::vec2(1.5, -1.5));
            painter.rect_stroke(front, 0, stroke, egui::StrokeKind::Inside);
            painter.line_segment([back.left_top(), back.right_top()], stroke);
            painter.line_segment([back.right_top(), back.right_bottom()], stroke);
        }
        CaptionButton::Close => {
            painter.line_segment([bounds.left_top(), bounds.right_bottom()], stroke);
            painter.line_segment([bounds.right_top(), bounds.left_bottom()], stroke);
        }
    }
    response.on_hover_text(label).clicked()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_caption_and_resize_edges_render_in_both_themes() {
        for (locale, width) in [(Locale::Russian, 440.0), (Locale::English, 900.0)] {
            let context = egui::Context::default();
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(width, 420.0),
                )),
                ..Default::default()
            };
            let mut output = context.run_ui(raw, |ui| {
                caption(ui, locale, |caption_ui| {
                    caption_ui.label("Модели");
                });
                resize_edges(ui);
            });
            assert!(!output.shapes.is_empty());
            output.textures_delta.clear();
        }
    }

    #[test]
    fn frameless_edges_cover_all_directions_without_overflow() {
        for size in [egui::vec2(440.0, 380.0), egui::vec2(900.0, 620.0)] {
            let bounds = Rect::from_min_size(egui::Pos2::ZERO, size);
            for direction in [
                ResizeDirection::NorthWest,
                ResizeDirection::NorthEast,
                ResizeDirection::SouthWest,
                ResizeDirection::SouthEast,
                ResizeDirection::North,
                ResizeDirection::South,
                ResizeDirection::West,
                ResizeDirection::East,
            ] {
                let edge = resize_region(bounds, direction);
                assert!(bounds.contains(edge.center()));
                assert!(edge.width() > 0.0 && edge.height() > 0.0);
            }
        }
    }
}
