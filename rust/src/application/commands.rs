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
    /// Normal finalization barrier: drain accepted audio in order, then finish the recognizer.
    /// Emergency `Stop` remains reserved for explicit preemption.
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
