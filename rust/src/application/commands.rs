//! Typed commands shared by Windows UI and Android input-service adapters.
use iris_live_stt_domain::{
    Owner,
    language::LanguageSelection,
    settings::{Appearance, Locale},
};

#[derive(Debug)]
pub enum Intent {
    RefreshModels,
    SelectModel(String),
    SetLanguages(LanguageSelection),
    SetLocale(Locale),
    SetAppearance(Appearance),
    ShowMicLevel(bool),
    SetMicrophoneDevice(Option<String>),
    Start(Owner),
    Pause(Owner),
    Resume(Owner),
    Stop(Owner),
    /// Drain already accepted audio in order, then finalize the recognizer.
    /// Windows voice OSD uses this instead of the emergency Stop path.
    Finalize(Owner),
    Backgrounded(Owner),
    Audio {
        generation: u64,
        pcm: Vec<f32>,
    },
    ClearTranscript,
    CaptureFailed(String),
    DismissError,
}

impl Intent {
    #[must_use]
    pub const fn is_urgent(&self) -> bool {
        matches!(self, Self::Stop(_) | Self::Backgrounded(_))
    }
}
