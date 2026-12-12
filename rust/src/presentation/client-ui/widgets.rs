//! Reusable Koba Production page composition, independent of OS adapters.
//! A single page heading and calm grouped sections replace nested giant cards.
use egui::{self, RichText, Ui};

pub fn page_header(ui: &mut Ui, title: &str, action: impl FnOnce(&mut Ui)) -> egui::Response {
    let (heading, ()) = egui::Sides::new().shrink_left().truncate().show(
        ui,
        |left| {
            left.add(egui::Label::new(RichText::new(title).size(25.0).strong()).truncate())
                .on_hover_text(title)
        },
        action,
    );
    ui.add_space((12.0 - ui.spacing().item_spacing.y).max(0.0));
    heading
}

pub fn section(ui: &mut Ui, heading: &str, content: impl FnOnce(&mut Ui)) {
    let padding = if ui.available_width() < 280.0 { 10 } else { 14 };
    egui::Frame::group(ui.style())
        .inner_margin(padding)
        .show(ui, |card| {
            card.set_min_width(card.available_width());
            card.add(egui::Label::new(RichText::new(heading).strong().size(15.0)).truncate())
                .on_hover_text(heading);
            card.add_space(7.0);
            content(card);
        });
    ui.add_space(12.0);
}

pub fn labeled_row(ui: &mut Ui, label: &str, action: impl FnOnce(&mut Ui)) {
    if ui.available_width() < 460.0 {
        ui.add(egui::Label::new(RichText::new(label).weak()).truncate())
            .on_hover_text(label);
        ui.horizontal_wrapped(action);
        return;
    }
    let label_width = (ui.available_width() * 0.30).min(160.0);
    ui.horizontal_top(|row| {
        row.allocate_ui_with_layout(
            egui::vec2(label_width, row.spacing().interact_size.y),
            egui::Layout::left_to_right(egui::Align::Center),
            |text| {
                text.add(egui::Label::new(label).truncate())
                    .on_hover_text(label);
            },
        );
        row.horizontal_wrapped(action);
    });
}
