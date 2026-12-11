//! Transactional offline settings, using Rust redb rather than a platform DB.
//! No credentials or microphone data are stored here.
use crate::model_directory::port_error;
use iris_live_stt_application::{PortError, SettingsPort};
use iris_live_stt_domain::{
    language::{LanguageSelection, LanguageTag},
    settings::{Appearance, Locale, Settings},
};
use redb::{Database, TableDefinition};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, path::Path};

const CONFIG: TableDefinition<&str, &str> = TableDefinition::new("settings");
const MAX_JSON: usize = 64 * 1024;

pub struct RedbSettingsStore {
    db: Database,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct SettingsDocument {
    schema: u32,
    locale: String,
    appearance: String,
    microphone_meter: bool,
    #[serde(default)]
    microphone_device: Option<String>,
    language_mode: String,
    languages: Vec<String>,
    selected_model: Option<String>,
    #[serde(default)]
    model_languages: BTreeMap<String, LanguageDocument>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct LanguageDocument {
    mode: String,
    codes: Vec<String>,
}

impl LanguageDocument {
    fn from_selection(value: &LanguageSelection) -> Self {
        Self {
            mode: if value.is_automatic() {
                "automatic"
            } else {
                "manual"
            }
            .into(),
            codes: value
                .selected()
                .iter()
                .map(|tag| tag.as_str().to_owned())
                .collect(),
        }
    }

    fn into_selection(self) -> Result<LanguageSelection, PortError> {
        match self.mode.as_str() {
            "automatic" if self.codes.is_empty() => Ok(LanguageSelection::Automatic),
            "manual" => {
                let selected: Vec<_> = self
                    .codes
                    .iter()
                    .map(|code| {
                        LanguageTag::parse(code)
                            .map_err(|error| PortError::new(format!("{error:?}")))
                    })
                    .collect::<Result<_, _>>()?;
                LanguageSelection::manual(selected.clone(), &selected)
                    .map_err(|error| PortError::new(format!("{error:?}")))
            }
            _ => Err(PortError::new("Invalid recognition language selection")),
        }
    }
}

fn valid_model_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
}

impl SettingsDocument {
    fn from_settings(settings: &Settings) -> Self {
        let language_mode = if settings.language_selection.is_automatic() {
            "automatic"
        } else {
            "manual"
        };
        let appearance = match settings.appearance {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        };
        let locale = match settings.locale {
            Locale::Russian => "ru",
            Locale::English => "en",
        };
        Self {
            schema: 1,
            locale: locale.into(),
            appearance: appearance.into(),
            microphone_meter: settings.microphone_meter,
            microphone_device: settings.microphone_device.clone(),
            language_mode: language_mode.into(),
            languages: settings
                .language_selection
                .selected()
                .iter()
                .map(|code| code.as_str().to_owned())
                .collect(),
            selected_model: settings.selected_model.clone(),
            model_languages: settings
                .model_languages
                .iter()
                .map(|(model, selection)| {
                    (model.clone(), LanguageDocument::from_selection(selection))
                })
                .collect(),
        }
    }

    fn into_settings(self) -> Result<Settings, PortError> {
        if self.schema != 1 {
            return Err(PortError::new("Unsupported settings format"));
        }
        let locale = match self.locale.as_str() {
            "ru" => Locale::Russian,
            "en" => Locale::English,
            _ => return Err(PortError::new("Invalid settings language")),
        };
        let appearance = match self.appearance.as_str() {
            "system" => Appearance::System,
            "dark" => Appearance::Dark,
            "light" => Appearance::Light,
            _ => return Err(PortError::new("Invalid settings appearance")),
        };
        let languages = LanguageDocument {
            mode: self.language_mode,
            codes: self.languages,
        }
        .into_selection()?;
        if self
            .selected_model
            .as_deref()
            .is_some_and(|id| !valid_model_id(id))
        {
            return Err(PortError::new("Invalid stored model ID"));
        }
        if self.microphone_device.as_ref().is_some_and(|name| {
            name.is_empty() || name.len() > 256 || name.chars().any(char::is_control)
        }) {
            return Err(PortError::new("Invalid stored microphone device"));
        }
        if self.model_languages.len() > 64 {
            return Err(PortError::new("Too many configured speech models"));
        }
        let mut model_languages = BTreeMap::new();
        for (model, preference) in self.model_languages {
            if !valid_model_id(&model) {
                return Err(PortError::new("Invalid language model identifier"));
            }
            model_languages.insert(model, preference.into_selection()?);
        }
        Ok(Settings {
            locale,
            appearance,
            microphone_meter: self.microphone_meter,
            microphone_device: self.microphone_device,
            language_selection: languages,
            model_languages,
            selected_model: self.selected_model,
        })
    }
}

impl RedbSettingsStore {
    /// Opens a transactional settings database at a platform-owned path.
    ///
    /// # Errors
    /// The directory or database is missing permissions or is corrupt.
    pub fn open(path: &Path) -> Result<Self, PortError> {
        let parent = path
            .parent()
            .ok_or_else(|| PortError::new("Settings database needs a directory"))?;
        fs::create_dir_all(parent).map_err(port_error)?;
        let db = Database::create(path).map_err(port_error)?;
        Ok(Self { db })
    }
}

impl SettingsPort for RedbSettingsStore {
    fn load(&self) -> Result<Settings, PortError> {
        let read = self.db.begin_read().map_err(port_error)?;
        let table = match read.open_table(CONFIG) {
            Ok(table) => table,
            Err(redb::TableError::TableDoesNotExist(_)) => return Ok(Settings::default()),
            Err(error) => return Err(port_error(error)),
        };
        let Some(value) = table.get("current").map_err(port_error)? else {
            return Ok(Settings::default());
        };
        let payload = value.value();
        if payload.len() > MAX_JSON {
            return Err(PortError::new("Settings exceed size limit"));
        }
        let document: SettingsDocument = serde_json::from_str(payload).map_err(port_error)?;
        document.into_settings()
    }

    fn save(&mut self, settings: &Settings) -> Result<(), PortError> {
        let document = SettingsDocument::from_settings(settings);
        let json = serde_json::to_string(&document).map_err(port_error)?;
        if json.len() > MAX_JSON {
            return Err(PortError::new("Settings exceed size limit"));
        }
        let write = self.db.begin_write().map_err(port_error)?;
        {
            let mut table = write.open_table(CONFIG).map_err(port_error)?;
            table.insert("current", json.as_str()).map_err(port_error)?;
        }
        write.commit().map_err(port_error)
    }
}

#[cfg(test)]
mod tests {
    use super::{RedbSettingsStore, SettingsPort};
    use iris_live_stt_domain::{
        language::{LanguageSelection, LanguageTag},
        settings::{Appearance, Settings},
    };
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn previous_settings_without_microphone_are_still_readable() -> Result<(), String> {
        let source = r#"{"schema":1,"locale":"ru","appearance":"system","microphone_meter":true,"language_mode":"automatic","languages":[],"selected_model":null}"#;
        let legacy: super::SettingsDocument =
            serde_json::from_str(source).map_err(|error| error.to_string())?;
        let parsed = legacy.into_settings().map_err(|error| error.detail)?;
        assert!(parsed.microphone_device.is_none());
        Ok(())
    }

    #[test]
    fn per_model_language_choices_roundtrip_and_legacy_settings() -> Result<(), String> {
        let source = r#"{"schema":1,"locale":"ru","appearance":"system","microphone_meter":true,"language_mode":"manual","languages":["ru"],"selected_model":"en-ru-uk"}"#;
        let document: super::SettingsDocument =
            serde_json::from_str(source).map_err(|error| error.to_string())?;
        let mut settings = document.into_settings().map_err(|error| error.detail)?;
        settings.activate_model("en-ru-uk");
        assert_eq!(settings.language_selection.selected()[0].as_str(), "ru");
        settings.activate_model("en-fa");
        settings.set_recognition_languages(LanguageSelection::Manual(vec![
            LanguageTag::parse("en").map_err(|error| format!("{error:?}"))?,
        ]));
        let json = serde_json::to_string(&super::SettingsDocument::from_settings(&settings))
            .map_err(|error| error.to_string())?;
        let stored: super::SettingsDocument =
            serde_json::from_str(&json).map_err(|error| error.to_string())?;
        let mut restored = stored.into_settings().map_err(|error| error.detail)?;
        assert_eq!(restored.language_selection.selected()[0].as_str(), "en");
        restored.activate_model("en-ru-uk");
        assert_eq!(restored.language_selection.selected()[0].as_str(), "ru");
        Ok(())
    }

    #[test]
    fn saves_settings_as_one_atomic_transaction() -> Result<(), String> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("koba-settings-{}-{nanos}", std::process::id()));
        let path = dir.join("settings.redb");
        let mut store = RedbSettingsStore::open(&path).map_err(|error| error.detail)?;
        assert_eq!(
            store.load().map_err(|error| error.detail)?,
            Settings::default()
        );
        let expected = Settings {
            appearance: Appearance::Dark,
            microphone_meter: false,
            selected_model: Some("en-ru-uk".into()),
            ..Settings::default()
        };
        store.save(&expected).map_err(|error| error.detail)?;
        drop(store);
        let reopened = RedbSettingsStore::open(&path).map_err(|error| error.detail)?;
        assert_eq!(reopened.load().map_err(|error| error.detail)?, expected);
        drop(reopened);
        fs::remove_dir_all(&dir).map_err(|error| error.to_string())
    }
}
