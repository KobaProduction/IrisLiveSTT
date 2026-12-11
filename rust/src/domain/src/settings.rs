//! Cross-platform settings are product data, not Android preferences or UI.
use crate::language::LanguageSelection;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Locale {
    #[default]
    Russian,
    English,
}

impl Locale {
    #[must_use]
    pub fn from_tag(tag: &str) -> Self {
        if tag
            .split(['-', '_'])
            .next()
            .is_some_and(|lang| lang.eq_ignore_ascii_case("ru"))
        {
            Self::Russian
        } else {
            Self::English
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Appearance {
    #[default]
    System,
    Dark,
    Light,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    pub locale: Locale,
    pub appearance: Appearance,
    pub microphone_meter: bool,
    pub microphone_device: Option<String>,
    pub language_selection: LanguageSelection,
    pub selected_model: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            locale: Locale::Russian,
            appearance: Appearance::System,
            microphone_meter: true,
            microphone_device: None,
            language_selection: LanguageSelection::Automatic,
            selected_model: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Locale, Settings};

    #[test]
    fn defaults_allow_offline_automatic_recognition() {
        let settings = Settings::default();
        assert!(settings.language_selection.is_automatic());
        assert!(settings.microphone_meter);
        assert_eq!(settings.appearance, Appearance::System);
        assert_eq!(Locale::from_tag("ru-RU"), Locale::Russian);
        assert_eq!(Locale::from_tag("en-US"), Locale::English);
    }
}
