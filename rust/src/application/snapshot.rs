//! Immutable client snapshot; renderers only borrow this, never poll ASR.
use crate::ports::ModelDescriptor;
use iris_live_stt_domain::{Phase, settings::Settings, transcript::Transcript};

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub revision: u64,
    pub phase: Phase,
    pub selected_model: Option<String>,
    pub models: Vec<ModelDescriptor>,
    pub transcript: Transcript,
    pub settings: Settings,
    pub last_error: Option<String>,
}

impl Snapshot {
    #[must_use]
    pub const fn recording(&self) -> bool {
        matches!(self.phase, Phase::Capturing(_))
    }
}
