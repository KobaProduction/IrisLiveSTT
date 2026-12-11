//! Shared responsive viewport classes used on Windows and Android.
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
