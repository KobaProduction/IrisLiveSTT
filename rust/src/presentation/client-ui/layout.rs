//! Shared responsive viewport classes used on Windows and Android.
use egui::{self, Ui};

/// The mobile shell must never depend on a four-button row fitting.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MobileNavigation {
    Selector,
    Grid,
    Row,
}

impl MobileNavigation {
    #[must_use]
    pub fn from_width(width: f32) -> Self {
        if !width.is_finite() || width < 300.0 {
            Self::Selector
        } else if width < 530.0 {
            Self::Grid
        } else {
            Self::Row
        }
    }
}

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

    #[must_use]
    pub const fn sidebar_width(self) -> f32 {
        match self {
            Self::Mobile => 0.0,
            Self::Tablet => 132.0,
            Self::Desktop => 180.0,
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
    use super::{MobileNavigation, Viewport};

    #[test]
    fn navigation_remains_usable_in_extremely_narrow_viewports() {
        for (width, expected) in [
            (130.0, MobileNavigation::Selector),
            (240.0, MobileNavigation::Selector),
            (299.0, MobileNavigation::Selector),
            (300.0, MobileNavigation::Grid),
            (390.0, MobileNavigation::Grid),
            (440.0, MobileNavigation::Grid),
            (529.0, MobileNavigation::Grid),
            (530.0, MobileNavigation::Row),
            (590.0, MobileNavigation::Row),
        ] {
            assert_eq!(MobileNavigation::from_width(width), expected);
        }
    }

    #[test]
    fn matching_blazer_breakpoints() {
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
