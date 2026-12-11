//! Original Iris Live STT palette with the same central style owner as Blazer.
use egui::{Color32, Context, Visuals};
use iris_live_stt_domain::settings::Appearance;

const ACCENT: Color32 = Color32::from_rgb(50, 121, 218);
const LIGHT_PANEL: Color32 = Color32::from_rgb(251, 253, 255);
const DARK_PANEL: Color32 = Color32::from_rgb(30, 37, 52);

pub fn apply(context: &Context, appearance: Appearance) {
    context.set_theme(match appearance {
        Appearance::System => egui::ThemePreference::System,
        Appearance::Dark => egui::ThemePreference::Dark,
        Appearance::Light => egui::ThemePreference::Light,
    });
    let mut dark = Visuals::dark();
    dark.panel_fill = DARK_PANEL;
    dark.window_fill = DARK_PANEL;
    dark.selection.stroke.color = ACCENT;
    dark.selection.bg_fill = ACCENT.gamma_multiply(0.35);
    let mut light = Visuals::light();
    light.panel_fill = LIGHT_PANEL;
    light.window_fill = LIGHT_PANEL;
    light.selection.stroke.color = ACCENT;
    light.selection.bg_fill = ACCENT.gamma_multiply(0.25);
    context.set_visuals_of(egui::Theme::Dark, dark);
    context.set_visuals_of(egui::Theme::Light, light);
}

pub const fn accent() -> Color32 {
    ACCENT
}
