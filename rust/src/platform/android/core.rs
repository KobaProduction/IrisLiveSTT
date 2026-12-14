//! Shared native Android core facade. The Android Java layer owns system
//! permissions, `AudioRecord`, IME `InputConnection` and `PackageInstaller`.
use iris_live_stt_application::SpeechApplication;
use iris_live_stt_application::{Intent, Snapshot};
use iris_live_stt_client_core::{AudioIngress, AudioIngressSender, ClientHandle};
use iris_live_stt_domain::{Phase, settings::Appearance};
use iris_live_stt_infrastructure::{ModelDirectory, NativeRecognizer, RedbSettingsStore};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{Arc, Mutex},
};

pub struct AndroidCore {
    handle: Arc<ClientHandle>,
    audio_ingress: Mutex<Option<AudioIngress>>,
}

impl AndroidCore {
    /// A process retains one client core across Activity and IME attachments.
    ///
    /// # Errors
    /// The provided sandbox folder is not writable or a native decoder worker
    /// cannot be created. No microphone permission is requested in Rust.
    pub fn open(storage: &Path) -> Result<Self, String> {
        // Preserve the model directory owned by the installed Android app.
        // Both existing Java IME and the Rust preview read filesDir/tinyasr;
        // never duplicate or migrate user packs without explicit consent.
        let models = ModelDirectory::new(storage.join("tinyasr"));
        let decoder = NativeRecognizer::new(models).map_err(|error| error.detail)?;
        let settings = RedbSettingsStore::open(&storage.join("settings.redb"))
            .map_err(|error| error.detail)?;
        let app = SpeechApplication::new(Box::new(decoder), Box::new(settings))
            .map_err(|error| error.detail)?;
        let handle = Arc::new(ClientHandle::spawn(app).map_err(|error| error.to_string())?);
        let audio_ingress =
            AudioIngress::spawn(handle.as_ref().clone()).map_err(|error| error.to_string())?;
        Ok(Self {
            handle,
            audio_ingress: Mutex::new(Some(audio_ingress)),
        })
    }

    #[must_use]
    pub fn client(&self) -> Arc<ClientHandle> {
        self.handle.clone()
    }

    #[must_use]
    pub fn audio_sender(&self) -> Option<AudioIngressSender> {
        self.audio_ingress.lock().ok()?.as_ref()?.sender()
    }

    #[must_use]
    pub fn snapshot(&self) -> Option<AndroidSnapshot> {
        self.handle.snapshot().map(AndroidSnapshot::from)
    }

    pub fn shutdown(&self) {
        if let Ok(mut ingress) = self.audio_ingress.lock()
            && let Some(mut ingress) = ingress.take()
        {
            let _ = ingress.finish();
        }
        self.handle.shutdown();
    }
}

/// Snapshot JSON is an adapter transport, not domain representation.
#[derive(Clone, Debug)]
pub struct AndroidSnapshot {
    pub data: Value,
}

impl From<Snapshot> for AndroidSnapshot {
    fn from(snapshot: Snapshot) -> Self {
        let phase = match snapshot.phase {
            Phase::Idle => "idle",
            Phase::Capturing(_) => "recording",
            Phase::Paused(_) => "paused",
            Phase::Releasing(_) => "stopping",
        };
        let locale = match snapshot.settings.locale {
            iris_live_stt_domain::settings::Locale::Russian => "ru",
            iris_live_stt_domain::settings::Locale::English => "en",
        };
        let appearance = match snapshot.settings.appearance {
            Appearance::System => "system",
            Appearance::Dark => "dark",
            Appearance::Light => "light",
        };
        Self {
            data: json!({
                "revision": snapshot.revision,
                "phase": phase,
                "generation": snapshot.transcript.generation(),
                "model": snapshot.selected_model,
                "models": snapshot.models.iter().map(|model| json!({
                    "id": model.id, "label": model.label,
                    "languages": model.languages.iter().map(iris_live_stt_domain::language::LanguageTag::as_str).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
                "final": snapshot.transcript.committed(),
                "partial": snapshot.transcript.partial(),
                "locale": locale,
                "appearance": appearance,
                "meter": snapshot.settings.microphone_meter,
                "autoLanguage": snapshot.settings.language_selection.is_automatic(),
                "languages": snapshot.settings.language_selection.selected().iter()
                    .map(iris_live_stt_domain::language::LanguageTag::as_str).collect::<Vec<_>>(),
                "error": snapshot.last_error,
            }),
        }
    }
}

#[must_use]
pub fn android_intent(command: i32, text: &str) -> Option<Intent> {
    use iris_live_stt_domain::Owner;
    match command {
        1 => Some(Intent::RefreshModels),
        2 if !text.is_empty() => Some(Intent::SelectModel(text.to_owned())),
        3 => Some(Intent::Start(Owner::VoiceKeyboard)),
        4 => Some(Intent::Pause(Owner::VoiceKeyboard)),
        5 => Some(Intent::Resume(Owner::VoiceKeyboard)),
        6 => Some(Intent::Stop(Owner::VoiceKeyboard)),
        7 => Some(Intent::ClearTranscript),
        8 => Some(Intent::Backgrounded(Owner::VoiceKeyboard)),
        9 => Some(Intent::Start(Owner::ActivityLive)),
        10 => Some(Intent::Stop(Owner::ActivityLive)),
        11 if !text.is_empty() && text.len() <= 512 => Some(Intent::CaptureFailed(text.to_owned())),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{AndroidCore, android_intent};
    use iris_live_stt_application::Intent;
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    #[test]
    fn android_core_is_available_without_java_or_microphone() -> Result<(), String> {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_nanos();
        let root =
            std::env::temp_dir().join(format!("koba-android-core-{}-{n}", std::process::id()));
        let app = AndroidCore::open(&root)?;
        let snapshot = app.snapshot().ok_or("Android core snapshot missing")?;
        assert_eq!(snapshot.data["phase"], "idle");
        assert_eq!(snapshot.data["autoLanguage"], true);
        assert!(app.snapshot().is_some());
        app.shutdown();
        drop(app);
        fs::remove_dir_all(root).map_err(|error| error.to_string())
    }

    #[test]
    fn android_commands_map_to_typed_intents() {
        assert!(matches!(android_intent(3, ""), Some(Intent::Start(_))));
        assert!(matches!(android_intent(6, ""), Some(Intent::Stop(_))));
        assert!(matches!(
            android_intent(7, ""),
            Some(Intent::ClearTranscript)
        ));
        assert!(android_intent(2, "").is_none());
        assert!(android_intent(222, "").is_none());
    }
}
