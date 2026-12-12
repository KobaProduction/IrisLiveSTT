//! Local-only Windows voice telemetry. No audio, words or editor identities
//! are retained or uploaded. Diagnostic timings are monotonic process values.
use iris_live_stt_domain::{Owner, Phase};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Default)]
pub struct VoiceSample {
    pub elapsed: Duration,
    pub words: usize,
    /// Queueing plus UI Automation delivery time, not acoustic ASR latency.
    pub editor_ms: Option<u32>,
    pub input_warnings: u32,
    pub dropped_chunks: u64,
}

#[derive(Default)]
pub struct VoiceTelemetry {
    start: Option<Instant>,
    paused_since: Option<Instant>,
    total_pause: Duration,
    baseline_bytes: usize,
    latest_ms: Option<u32>,
    warnings: u32,
}

impl VoiceTelemetry {
    pub fn begin(&mut self, baseline: &str) {
        self.start = Some(Instant::now());
        self.paused_since = None;
        self.total_pause = Duration::ZERO;
        self.baseline_bytes = baseline.len();
        self.latest_ms = None;
        self.warnings = 0;
    }

    pub fn observe(&mut self, phase: Phase) {
        let paused = phase == Phase::Paused(Owner::VoiceKeyboard);
        if paused && self.paused_since.is_none() {
            self.paused_since = Some(Instant::now());
        } else if !paused && let Some(since) = self.paused_since.take() {
            self.total_pause += since.elapsed();
        }
    }

    pub fn delivered(&mut self, latency: Duration) {
        self.latest_ms = Some(u32::try_from(latency.as_millis()).unwrap_or(u32::MAX));
    }

    pub const fn warning(&mut self) {
        self.warnings = self.warnings.saturating_add(1);
    }

    #[must_use]
    pub fn sample(&self, transcript: &str, dropped_chunks: u64) -> VoiceSample {
        let counted = transcript.get(self.baseline_bytes..).unwrap_or("");
        let elapsed = self.start.map_or(Duration::ZERO, |start| {
            let time = self.paused_since.unwrap_or_else(Instant::now);
            time.duration_since(start).saturating_sub(self.total_pause)
        });
        VoiceSample {
            elapsed,
            words: counted.split_whitespace().count(),
            editor_ms: self.latest_ms,
            input_warnings: self.warnings,
            dropped_chunks,
        }
    }

    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

#[cfg(test)]
mod tests {
    use super::VoiceTelemetry;
    use iris_live_stt_domain::{Owner, Phase};
    use std::time::Duration;

    #[test]
    fn only_words_from_this_session_are_counted() {
        let mut stats = VoiceTelemetry::default();
        stats.begin("прежде было");
        stats.delivered(Duration::from_millis(43));
        stats.warning();
        let sample = stats.sample("прежде было новые два слова", 3);
        assert_eq!(sample.words, 3);
        assert_eq!(sample.editor_ms, Some(43));
        assert_eq!(sample.input_warnings, 1);
        assert_eq!(sample.dropped_chunks, 3);
        stats.observe(Phase::Paused(Owner::VoiceKeyboard));
        let paused = stats.sample("прежде было новые два слова", 3);
        assert!(paused.elapsed <= sample.elapsed + Duration::from_secs(1));
    }
}
