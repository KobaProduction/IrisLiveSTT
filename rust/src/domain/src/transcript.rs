//! Bounded, revisioned transcription without duplicate final segments.
const MAX_TRANSCRIPT_BYTES: usize = 1_048_576;
const MAX_PARTIAL_BYTES: usize = 16_384;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TranscriptError {
    TooLarge,
    StaleGeneration,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Transcript {
    committed: String,
    partial: String,
    generation: u64,
    revision: u64,
}

impl Transcript {
    #[must_use]
    pub fn committed(&self) -> &str {
        &self.committed
    }
    #[must_use]
    pub fn partial(&self) -> &str {
        &self.partial
    }
    #[must_use]
    pub const fn generation(&self) -> u64 {
        self.generation
    }
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.committed.is_empty() && self.partial.is_empty()
    }

    /// Format an interim fragment relative to the committed text in THIS
    /// editor, not historical speech committed into another editor.
    #[must_use]
    pub fn inline_partial_after(committed_in_editor: &str, partial: &str) -> String {
        if partial.is_empty() {
            String::new()
        } else if needs_space(committed_in_editor, partial) {
            format!(" {partial}")
        } else {
            partial.to_owned()
        }
    }

    /// Final text is appended once per ASR commit callback; consumers must
    /// label callbacks by generation to exclude pre-clear words.
    ///
    /// # Errors
    /// Stale callbacks and excessive transcripts are rejected.
    pub fn append_final(&mut self, generation: u64, text: &str) -> Result<bool, TranscriptError> {
        self.check_generation(generation)?;
        let clean = text.trim();
        if clean.is_empty() {
            return Ok(false);
        }
        let gap = usize::from(needs_space(&self.committed, clean));
        if self.committed.len() + clean.len() + gap > MAX_TRANSCRIPT_BYTES {
            return Err(TranscriptError::TooLarge);
        }
        if gap != 0 {
            self.committed.push(' ');
        }
        self.committed.push_str(clean);
        self.partial.clear();
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }

    /// Replaces only the short interim hypothesis, not committed words.
    ///
    /// # Errors
    /// Stale generations and partial text over the memory limit are rejected.
    pub fn set_partial(&mut self, generation: u64, text: &str) -> Result<bool, TranscriptError> {
        self.check_generation(generation)?;
        let clean = text.trim();
        if clean.len() > MAX_PARTIAL_BYTES {
            return Err(TranscriptError::TooLarge);
        }
        if self.partial == clean {
            return Ok(false);
        }
        self.partial.clear();
        self.partial.push_str(clean);
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }

    pub fn clear(&mut self) {
        self.committed.clear();
        self.partial.clear();
        self.generation = self.generation.saturating_add(1);
        self.revision = self.revision.saturating_add(1);
    }

    const fn check_generation(&self, received: u64) -> Result<(), TranscriptError> {
        if self.generation == received {
            Ok(())
        } else {
            Err(TranscriptError::StaleGeneration)
        }
    }
}

fn needs_space(previous: &str, next: &str) -> bool {
    !previous.is_empty()
        && !previous.ends_with(char::is_whitespace)
        && !next.starts_with([',', '.', '!', '?', ';', ':', ')', ']', '}', '…'])
        && !previous.ends_with(['(', '[', '{', '«'])
}

#[cfg(test)]
mod tests {
    use super::{Transcript, TranscriptError};

    #[test]
    fn commits_do_not_replace_previous_words() -> Result<(), TranscriptError> {
        let mut transcript = Transcript::default();
        let generation = transcript.generation();
        transcript.set_partial(generation, "Hello")?;
        transcript.append_final(generation, "Hello")?;
        transcript.set_partial(generation, "my")?;
        transcript.append_final(generation, "my")?;
        transcript.append_final(generation, "friend")?;
        transcript.append_final(generation, ".")?;
        assert_eq!(transcript.committed(), "Hello my friend.");
        assert_eq!(transcript.partial(), "");
        Ok(())
    }

    #[test]
    fn provisional_text_preserves_final_separator_rules() -> Result<(), TranscriptError> {
        let mut transcript = Transcript::default();
        transcript.set_partial(0, "Hello")?;
        assert_eq!(
            Transcript::inline_partial_after("", transcript.partial()),
            "Hello"
        );
        transcript.append_final(0, "Hello")?;
        transcript.set_partial(0, "world")?;
        assert_eq!(
            Transcript::inline_partial_after("Hello", transcript.partial()),
            " world"
        );
        transcript.set_partial(0, ",")?;
        assert_eq!(
            Transcript::inline_partial_after("Hello", transcript.partial()),
            ","
        );
        transcript.set_partial(0, "")?;
        assert_eq!(
            Transcript::inline_partial_after("Hello", transcript.partial()),
            ""
        );
        Ok(())
    }

    #[test]
    fn clear_rejects_queued_callbacks_from_previous_generation() -> Result<(), TranscriptError> {
        let mut transcript = Transcript::default();
        transcript.append_final(0, "old")?;
        transcript.clear();
        assert_eq!(
            transcript.append_final(0, "late"),
            Err(TranscriptError::StaleGeneration)
        );
        transcript.append_final(1, "new")?;
        assert_eq!(transcript.committed(), "new");
        Ok(())
    }
}
