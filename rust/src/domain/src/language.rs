//! Recognition language choice is a domain invariant, not an IME checkbox rule.
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LanguageTag(String);

impl LanguageTag {
    /// Accepts bounded BCP-47-like tags and the native model's longer dialect labels.
    ///
    /// # Errors
    /// Empty, malformed, or oversized tags are rejected.
    pub fn parse(tag: &str) -> Result<Self, LanguageError> {
        let components: Vec<&str> = tag.split(['-', '_']).collect();
        let valid = !tag.is_empty()
            && tag.len() <= 32
            && !components.is_empty()
            && components.iter().all(|part| {
                !part.is_empty()
                    && part.len() <= 16
                    && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
            })
            && components.first().is_some_and(|part| {
                (2..=3).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphabetic())
            });
        if !valid {
            return Err(LanguageError::InvalidTag);
        }
        Ok(Self(tag.to_ascii_lowercase()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LanguageError {
    InvalidTag,
    EmptyManualSelection,
    UnsupportedSelection,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum LanguageSelection {
    #[default]
    Automatic,
    Manual(Vec<LanguageTag>),
}

impl LanguageSelection {
    /// Removes duplicate tags and validates manual selection against the
    /// languages advertised by the loaded model.
    ///
    /// # Errors
    /// The selection fails if empty or unsupported by the active model.
    pub fn manual(
        selected: Vec<LanguageTag>,
        available: &[LanguageTag],
    ) -> Result<Self, LanguageError> {
        let allowed: BTreeSet<&LanguageTag> = available.iter().collect();
        let unique: BTreeSet<LanguageTag> = selected.into_iter().collect();
        if unique.is_empty() {
            return Err(LanguageError::EmptyManualSelection);
        }
        if !unique.iter().all(|tag| allowed.contains(tag)) {
            return Err(LanguageError::UnsupportedSelection);
        }
        Ok(Self::Manual(unique.into_iter().collect()))
    }

    #[must_use]
    pub const fn is_automatic(&self) -> bool {
        matches!(self, Self::Automatic)
    }

    #[must_use]
    pub fn selected(&self) -> &[LanguageTag] {
        match self {
            Self::Automatic => &[],
            Self::Manual(tags) => tags,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{LanguageError, LanguageSelection, LanguageTag};

    #[test]
    fn rejects_empty_or_unknown_manual_languages() -> Result<(), LanguageError> {
        let en = LanguageTag::parse("EN")?;
        let ru = LanguageTag::parse("ru")?;
        let allowed = [en.clone(), ru.clone()];
        assert_eq!(en.as_str(), "en");
        assert_eq!(
            LanguageSelection::manual(vec![], &allowed),
            Err(LanguageError::EmptyManualSelection)
        );
        assert_eq!(
            LanguageSelection::manual(vec![LanguageTag::parse("uk")?], &allowed),
            Err(LanguageError::UnsupportedSelection)
        );
        assert_eq!(
            LanguageTag::parse("nonsense-tag-too-long-xxxxxxxxxxxxx"),
            Err(LanguageError::InvalidTag)
        );
        let selection = LanguageSelection::manual(vec![ru, en.clone(), en], &allowed)?;
        assert_eq!(selection.selected().len(), 2);
        Ok(())
    }

    #[test]
    fn recognizes_bounded_native_arabic_and_uzbek_dialect_codes() -> Result<(), LanguageError> {
        for code in [
            "ar-Levantine",
            "ar-Gulf",
            "ar-EG",
            "ar-MR",
            "uz-Latn",
            "uz-Latin-Russian",
            "uz-Cyrl",
            "zh-Hans",
            "zh-Hant",
        ] {
            let parsed = LanguageTag::parse(code)?;
            assert_eq!(parsed.as_str(), code.to_ascii_lowercase());
        }
        for invalid in ["ar-", "ar/Levantine", "ar-12345678901234567"] {
            assert_eq!(LanguageTag::parse(invalid), Err(LanguageError::InvalidTag));
        }
        Ok(())
    }

    #[test]
    fn auto_never_inherits_a_manual_allowlist() -> Result<(), LanguageError> {
        let tag = LanguageTag::parse("en")?;
        let manual = LanguageSelection::manual(vec![tag.clone()], &[tag])?;
        assert!(!manual.is_automatic());
        assert!(LanguageSelection::Automatic.is_automatic());
        assert!(LanguageSelection::Automatic.selected().is_empty());
        Ok(())
    }
}
