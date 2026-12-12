//! Shared responsive viewport classes used on Windows and Android.
use egui::{self, Ui};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Viewport {
    Mobile,
    Tablet,
    Desktop,
}

impl Viewport {
    #[must_use]
    pub fn from_width(width: f32) -> Self {
        if !width.is_finite() || width < 600.0 {
            Self::Mobile
        } else if width < 900.0 {
            Self::Tablet
        } else {
            Self::Desktop
        }
    }

    /// Keep a stable gutter for the floating scrollbar, as in Blazer.
    pub fn vertical_scroll(self, ui: &mut Ui, salt: &str, content: impl FnOnce(&mut Ui)) {
        let gutter = self.inset().max(12);
        ui.scope(|ui| {
            ui.spacing_mut().scroll = egui::style::ScrollStyle {
                floating: true,
                bar_width: 6.0,
                floating_width: 6.0,
                ..egui::style::ScrollStyle::solid()
            };
            egui::ScrollArea::vertical()
                .id_salt(salt)
                .max_width(ui.available_width())
                .min_scrolled_width(0.0)
                .min_scrolled_height(0.0)
                .auto_shrink([false, false])
                .content_margin(egui::Margin {
                    right: gutter,
                    ..egui::Margin::ZERO
                })
                .show(ui, content);
        });
    }

    #[must_use]
    pub const fn inset(self) -> i8 {
        match self {
            Self::Mobile => 10,
            Self::Tablet => 16,
            Self::Desktop => 24,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Viewport;

    #[test]
    fn logical_breakpoints_for_content_padding() {
        for (width, expected) in [
            (0.0, Viewport::Mobile),
            (599.9, Viewport::Mobile),
            (600.0, Viewport::Tablet),
            (899.9, Viewport::Tablet),
            (900.0, Viewport::Desktop),
            (f32::NAN, Viewport::Mobile),
        ] {
            assert_eq!(Viewport::from_width(width), expected);
        }
    }
}
