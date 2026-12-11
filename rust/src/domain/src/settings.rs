//! Cross-platform settings are product data, not Android preferences or UI.
use crate::language::LanguageSelection;
use std::collections::BTreeMap;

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
    /// Active model's selection, retained for the existing application/Android API.
    pub language_selection: LanguageSelection,
    /// Per-model preferences, matching the Android model settings behavior.
    pub model_languages: BTreeMap<String, LanguageSelection>,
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
            model_languages: BTreeMap::new(),
            selected_model: None,
        }
    }
}

impl Settings {
    /// Store the previous model's selection, then activate this model's own
    /// choice; no model ever inherits another model's language restrictions.
    pub fn activate_model(&mut self, model: &str) {
        if let Some(previous) = &self.selected_model {
            self.model_languages
                .insert(previous.clone(), self.language_selection.clone());
        }
        self.language_selection = self.model_languages.get(model).cloned().unwrap_or_default();
        self.selected_model = Some(model.to_owned());
    }

    pub fn set_recognition_languages(&mut self, selection: LanguageSelection) {
        if let Some(model) = &self.selected_model {
            self.model_languages
                .insert(model.clone(), selection.clone());
        }
        self.language_selection = selection;
    }
}

#[cfg(test)]
mod tests {
    use super::{Appearance, Locale, Settings};
    use crate::language::{LanguageSelection, LanguageTag};

    #[test]
    fn independent_language_selection_for_each_model() -> Result<(), crate::language::LanguageError>
    {
        let ru = LanguageTag::parse("ru")?;
        let en = LanguageTag::parse("en")?;
        let mut settings = Settings::default();
        settings.activate_model("en-ru-uk");
        settings.set_recognition_languages(LanguageSelection::Manual(vec![ru.clone()]));
        settings.activate_model("en-fa");
        assert!(settings.language_selection.is_automatic());
        settings.set_recognition_languages(LanguageSelection::Manual(vec![en.clone()]));
        settings.activate_model("en-ru-uk");
        assert_eq!(settings.language_selection.selected(), &[ru]);
        settings.activate_model("en-fa");
        assert_eq!(settings.language_selection.selected(), &[en]);
        Ok(())
    }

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
