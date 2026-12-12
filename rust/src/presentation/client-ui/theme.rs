//! Koba Production desktop presentation palette.
//! The token values follow Koba PC Manager's neutral-light/neutral-dark UI,
//! while the live-recording accent remains Iris-owned.
use egui::{Color32, Context, Visuals};
use iris_live_stt_domain::settings::Appearance;

const SIGNAL: Color32 = Color32::from_rgb(63, 182, 152);

pub fn apply(context: &Context, appearance: Appearance) {
    context.set_theme(match appearance {
        Appearance::System => egui::ThemePreference::System,
        Appearance::Dark => egui::ThemePreference::Dark,
        Appearance::Light => egui::ThemePreference::Light,
    });

    let mut dark = Visuals::dark();
    dark.panel_fill = Color32::from_gray(27);
    dark.window_fill = Color32::from_gray(27);
    dark.extreme_bg_color = Color32::from_gray(19);
    dark.weak_text_color = Some(Color32::from_gray(172));
    dark.widgets.noninteractive.bg_fill = Color32::from_gray(34);
    dark.widgets.noninteractive.bg_stroke.color = Color32::from_gray(71);
    dark.widgets.noninteractive.fg_stroke.color = Color32::from_gray(224);
    dark.widgets.inactive.bg_fill = Color32::from_gray(51);
    dark.widgets.inactive.weak_bg_fill = Color32::from_gray(51);
    dark.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_gray(91));
    dark.widgets.inactive.fg_stroke.color = Color32::from_gray(241);
    dark.selection.bg_fill = Color32::from_gray(221);
    dark.selection.stroke.color = Color32::from_gray(21);

    let mut light = Visuals::light();
    light.panel_fill = Color32::from_gray(246);
    light.window_fill = Color32::from_gray(246);
    light.extreme_bg_color = Color32::from_gray(235);
    light.weak_text_color = Some(Color32::from_gray(83));
    light.widgets.noninteractive.fg_stroke.color = Color32::from_gray(46);
    light.widgets.inactive.fg_stroke.color = Color32::from_gray(30);
    light.widgets.inactive.bg_stroke = egui::Stroke::new(1.0, Color32::from_gray(155));
    light.selection.bg_fill = Color32::from_gray(32);
    light.selection.stroke.color = Color32::from_gray(249);
    context.set_visuals_of(egui::Theme::Dark, dark);
    context.set_visuals_of(egui::Theme::Light, light);

    context.all_styles_mut(|style| {
        style.spacing.interact_size.y = 32.0;
        style.spacing.item_spacing.y = 8.0;
        style.spacing.combo_width = 148.0;
        for widget in [
            &mut style.visuals.widgets.noninteractive,
            &mut style.visuals.widgets.inactive,
            &mut style.visuals.widgets.hovered,
            &mut style.visuals.widgets.active,
            &mut style.visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::same(6);
        }
    });
}

#[must_use]
pub const fn signal() -> Color32 {
    SIGNAL
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::Theme;

    #[test]
    fn neutral_palette_and_control_metrics_match_koba_manager() {
        let context = Context::default();
        apply(&context, Appearance::Dark);
        let style = context.style_of(Theme::Dark);
        assert_eq!(style.visuals.panel_fill, Color32::from_gray(27));
        assert_eq!(style.visuals.extreme_bg_color, Color32::from_gray(19));
        assert!((style.spacing.interact_size.y - 32.0).abs() < f32::EPSILON);
        assert!((style.spacing.item_spacing.y - 8.0).abs() < f32::EPSILON);
        assert_eq!(
            style.visuals.widgets.inactive.corner_radius,
            egui::CornerRadius::same(6)
        );
        apply(&context, Appearance::Light);
        assert_eq!(
            context.style_of(Theme::Light).visuals.panel_fill,
            Color32::from_gray(246)
        );
    }
}
