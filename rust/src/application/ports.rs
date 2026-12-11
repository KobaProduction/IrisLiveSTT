//! The application owns contracts; concrete adapters live in infrastructure.
use iris_live_stt_domain::{
    language::{LanguageSelection, LanguageTag},
    settings::Settings,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelDescriptor {
    pub id: String,
    pub label: String,
    pub languages: Vec<LanguageTag>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PortError {
    pub detail: String,
}

impl PortError {
    #[must_use]
    pub fn new(detail: impl Into<String>) -> Self {
        Self {
            detail: detail.into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpeechEvent {
    Final(String),
    Partial(String),
    Language(LanguageTag),
}

/// One `SpeechPort` instance belongs to the serialized client worker.
/// Errors include model-load, decoder and microphone resource failures.
pub trait SpeechPort: Send {
    /// # Errors
    /// Model metadata could not be enumerated or validated.
    fn models(&self) -> Result<Vec<ModelDescriptor>, PortError>;
    /// # Errors
    /// A chosen model is absent or invalid; returns metadata from its real files.
    fn languages(&self, model: &str) -> Result<Vec<LanguageTag>, PortError>;
    /// # Errors
    /// The model is missing, malformed or another session owns the decoder.
    fn start(&mut self, model: &str, languages: &LanguageSelection) -> Result<(), PortError>;
    /// # Errors
    /// The current decoder is unavailable or rejects the PCM frame.
    fn push(&mut self, pcm_16k_mono: &[f32]) -> Result<Vec<SpeechEvent>, PortError>;
    /// # Errors
    /// The native decoder fails to finalize its current segment.
    fn finish(&mut self) -> Result<Vec<SpeechEvent>, PortError>;
    /// # Errors
    /// The current native segment cannot be cleared safely.
    fn clear_segment(&mut self) -> Result<(), PortError>;
}

pub trait SettingsPort: Send {
    /// # Errors
    /// Persisted settings cannot be read or validated.
    fn load(&self) -> Result<Settings, PortError>;
    /// # Errors
    /// A settings update cannot be persisted atomically.
    fn save(&mut self, settings: &Settings) -> Result<(), PortError>;
}
