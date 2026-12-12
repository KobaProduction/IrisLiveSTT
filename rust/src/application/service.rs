use crate::{
    commands::Intent,
    ports::{ModelDescriptor, PortError, SettingsPort, SpeechEvent, SpeechPort},
    snapshot::Snapshot,
};
use iris_live_stt_domain::{
    Command, Owner, Phase, SessionCoordinator, language::LanguageSelection, settings::Settings,
    transcript::Transcript,
};

/// One instance is owned by the client-core worker. This use case never
/// constructs an Android Activity, an egui widget or a storage backend.
pub struct SpeechApplication {
    engine: Box<dyn SpeechPort>,
    settings_port: Box<dyn SettingsPort>,
    settings: Settings,
    session: SessionCoordinator,
    transcript: Transcript,
    models: Vec<ModelDescriptor>,
    selected_model: Option<String>,
    last_error: Option<String>,
    revision: u64,
}

impl SpeechApplication {
    /// Inject independent ASR and settings adapters from the platform root.
    ///
    /// # Errors
    /// Failure to read settings or enumerate model metadata blocks startup.
    pub fn new(
        engine: Box<dyn SpeechPort>,
        settings_port: Box<dyn SettingsPort>,
    ) -> Result<Self, PortError> {
        let mut settings = settings_port.load()?;
        let mut models = engine.models()?;
        let mut selected_model = initial_model(&models, settings.selected_model.as_deref());
        let mut last_error = None;
        if let Some(id) = selected_model.as_deref()
            && let Err(error) = load_model_languages(engine.as_ref(), &mut models, id)
        {
            last_error = Some(format!("Model {id}: {}", error.detail));
            selected_model = None;
        }
        if let Some(id) = selected_model.as_deref() {
            settings.activate_model(id);
        } else {
            settings.selected_model = None;
        }
        Ok(Self {
            engine,
            settings_port,
            settings,
            session: SessionCoordinator::default(),
            transcript: Transcript::default(),
            models,
            selected_model,
            last_error,
            revision: 0,
        })
    }

    #[must_use]
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            revision: self.revision,
            phase: self.session.snapshot().phase,
            selected_model: self.selected_model.clone(),
            models: self.models.clone(),
            transcript: self.transcript.clone(),
            settings: self.settings.clone(),
            last_error: self.last_error.clone(),
        }
    }

    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Audio with unchanged hypotheses is not a GUI state change: avoid
    /// cloning large transcripts and repainting every silent WASAPI frame.
    pub fn dispatch(&mut self, intent: Intent) {
        let audio = matches!(&intent, Intent::Audio { .. });
        let transcript_revision = self.transcript.revision();
        let previous_error = self.last_error.clone();
        let result = self.execute(intent);
        self.last_error = result.err().map(|error| error.detail);
        if !audio
            || self.transcript.revision() != transcript_revision
            || self.last_error != previous_error
        {
            self.revision = self.revision.saturating_add(1);
        }
    }

    fn execute(&mut self, intent: Intent) -> Result<(), PortError> {
        match intent {
            Intent::RefreshModels => self.refresh_models(),
            Intent::SelectModel(id) => self.select_model(id),
            Intent::SetLanguages(selection) => self.set_languages(selection),
            Intent::SetLocale(locale) => self.edit_settings(|settings| settings.locale = locale),
            Intent::SetAppearance(value) => {
                self.edit_settings(|settings| settings.appearance = value)
            }
            Intent::ShowMicLevel(value) => {
                self.edit_settings(|settings| settings.microphone_meter = value)
            }
            Intent::SetMicrophoneDevice(name) => self.set_microphone_device(name),
            Intent::Start(owner) => self.start(owner),
            Intent::Pause(owner) => self.pause(owner),
            Intent::Resume(owner) => self.resume(owner),
            Intent::Stop(owner) | Intent::Finalize(owner) | Intent::Backgrounded(owner) => {
                self.stop(owner)
            }
            Intent::Audio { generation, pcm } => self.audio(generation, &pcm),
            Intent::ClearTranscript => self.clear_transcript(),
            Intent::CaptureFailed(reason) => self.capture_failed(reason),
            Intent::DismissError => Ok(()),
        }
    }

    fn set_microphone_device(&mut self, value: Option<String>) -> Result<(), PortError> {
        if self.session.snapshot().phase != Phase::Idle {
            return Err(PortError::new(
                "Stop the microphone before changing its source",
            ));
        }
        if value.as_ref().is_some_and(|name| {
            name.is_empty() || name.len() > 256 || name.chars().any(char::is_control)
        }) {
            return Err(PortError::new("Invalid microphone device name"));
        }
        self.edit_settings(|settings| settings.microphone_device = value)
    }

    fn refresh_models(&mut self) -> Result<(), PortError> {
        let mut models = self.engine.models()?;
        let selected = initial_model(&models, self.selected_model.as_deref());
        if let Some(id) = selected.as_deref() {
            load_model_languages(self.engine.as_ref(), &mut models, id)?;
        }
        self.models = models;
        self.selected_model = selected;
        if let Some(id) = self.selected_model.as_deref() {
            self.settings.activate_model(id);
        } else {
            self.settings.selected_model = None;
        }
        Ok(())
    }

    fn select_model(&mut self, id: String) -> Result<(), PortError> {
        if self.session.snapshot().phase != Phase::Idle {
            return Err(PortError::new("Stop recognition before changing model"));
        }
        let slot = self
            .models
            .iter()
            .position(|item| item.id == id)
            .ok_or_else(|| PortError::new("Unknown model"))?;
        let languages = self.engine.languages(&id)?;
        self.models[slot].languages = languages;
        let mut candidate = self.settings.clone();
        candidate.activate_model(&id);
        Self::validate_languages(&candidate.language_selection, &self.models[slot])?;
        self.edit_settings(|settings| settings.activate_model(&id))?;
        self.selected_model = Some(id);
        Ok(())
    }

    fn edit_settings(&mut self, edit: impl FnOnce(&mut Settings)) -> Result<(), PortError> {
        let mut candidate = self.settings.clone();
        edit(&mut candidate);
        self.settings_port.save(&candidate)?;
        self.settings = candidate;
        Ok(())
    }

    fn set_languages(&mut self, selection: LanguageSelection) -> Result<(), PortError> {
        if !matches!(
            self.session.snapshot().phase,
            Phase::Idle | Phase::Paused(Owner::VoiceKeyboard)
        ) {
            return Err(PortError::new(
                "Pause or finish dictation before changing model languages",
            ));
        }
        if let Some(model) = self.active_model() {
            Self::validate_languages(&selection, model)?;
        }
        self.edit_settings(|settings| settings.set_recognition_languages(selection))
    }

    fn validate_languages(
        selection: &LanguageSelection,
        model: &ModelDescriptor,
    ) -> Result<(), PortError> {
        if selection.is_automatic() {
            return Ok(());
        }
        let selected = selection.selected().to_vec();
        LanguageSelection::manual(selected, &model.languages)
            .map(|_| ())
            .map_err(|error| PortError::new(format!("Language selection: {error:?}")))
    }

    fn active_model(&self) -> Option<&ModelDescriptor> {
        self.models
            .iter()
            .find(|model| self.selected_model.as_ref() == Some(&model.id))
    }

    fn start(&mut self, owner: Owner) -> Result<(), PortError> {
        if self.session.snapshot().phase != Phase::Idle {
            return Err(PortError::new(
                "Microphone belongs to another active session",
            ));
        }
        let model = self
            .selected_model
            .clone()
            .ok_or_else(|| PortError::new("Select a model first"))?;
        self.engine
            .start(&model, &self.settings.language_selection)?;
        self.session.dispatch(Command::Start(owner));
        Ok(())
    }

    fn pause(&mut self, owner: Owner) -> Result<(), PortError> {
        if self.session.snapshot().phase != Phase::Capturing(owner) {
            return Err(PortError::new("Session is not recording"));
        }
        let events = self.engine.finish()?;
        self.apply_events(events)?;
        // A paused decoder has no live interim hypothesis. Do not replay a
        // stale partial when Windows reattaches to an external editor.
        self.transcript
            .set_partial(self.transcript.generation(), "")
            .map_err(|error| PortError::new(format!("Transcript pause: {error:?}")))?;
        self.session.dispatch(Command::Pause(owner));
        Ok(())
    }

    fn resume(&mut self, owner: Owner) -> Result<(), PortError> {
        if self.session.snapshot().phase != Phase::Paused(owner) {
            return Err(PortError::new("Session is not paused"));
        }
        let model = self
            .selected_model
            .clone()
            .ok_or_else(|| PortError::new("Missing active model"))?;
        self.engine
            .start(&model, &self.settings.language_selection)?;
        self.session.dispatch(Command::Resume(owner));
        Ok(())
    }

    fn stop(&mut self, owner: Owner) -> Result<(), PortError> {
        let current = self.session.snapshot().phase;
        if !matches!(current, Phase::Capturing(who) | Phase::Paused(who) if who == owner) {
            return Err(PortError::new("Session belongs to another owner"));
        }
        self.session.dispatch(Command::Stop(owner));
        let result = self.engine.finish().and_then(|events| {
            self.apply_events(events)?;
            self.transcript
                .set_partial(self.transcript.generation(), "")
                .map_err(|error| PortError::new(format!("Transcript stop: {error:?}")))?;
            Ok(())
        });
        // A failed native finalization must not strand the session forever in
        // Releasing: release ownership and surface the error to the caller.
        self.session.dispatch(Command::Released(owner));
        result
    }

    fn capture_failed(&mut self, reason: String) -> Result<(), PortError> {
        if let Phase::Capturing(owner) = self.session.snapshot().phase {
            self.stop(owner)?;
        }
        Err(PortError::new(reason))
    }

    fn audio(&mut self, generation: u64, pcm: &[f32]) -> Result<(), PortError> {
        // WASAPI/CPAL may deliver already-queued PCM after a Pause/Stop
        // was acknowledged. It is not a user-visible error: discard it.
        if !matches!(self.session.snapshot().phase, Phase::Capturing(_)) {
            return Ok(());
        }
        if pcm.len() > 64_000
            || pcm
                .iter()
                .any(|sample| !sample.is_finite() || sample.abs() > 1.0)
        {
            return Err(PortError::new("Invalid PCM chunk"));
        }
        if generation != self.transcript.generation() {
            return Ok(());
        }
        let events = self.engine.push(pcm)?;
        self.apply_events(events)
    }

    fn clear_transcript(&mut self) -> Result<(), PortError> {
        if matches!(self.session.snapshot().phase, Phase::Capturing(_)) {
            self.engine.clear_segment()?;
        }
        self.transcript.clear();
        Ok(())
    }

    fn apply_events(&mut self, events: Vec<SpeechEvent>) -> Result<(), PortError> {
        let generation = self.transcript.generation();
        for event in events {
            let result = match event {
                SpeechEvent::Final(text) => {
                    self.transcript.append_final(generation, &text).map(|_| ())
                }
                SpeechEvent::Partial(text) => {
                    self.transcript.set_partial(generation, &text).map(|_| ())
                }
                SpeechEvent::Language(_) => Ok(()),
            };
            result.map_err(|error| PortError::new(format!("Transcript update: {error:?}")))?;
        }
        Ok(())
    }
}

fn load_model_languages(
    engine: &dyn SpeechPort,
    models: &mut [ModelDescriptor],
    id: &str,
) -> Result<(), PortError> {
    let languages = engine.languages(id)?;
    if let Some(model) = models.iter_mut().find(|model| model.id == id) {
        model.languages = languages;
    }
    Ok(())
}

/// Preserve explicit user selection. Only the known EN/RU/UK pack is selected
/// automatically; arbitrary imported packs still require a conscious choice.
fn initial_model(models: &[ModelDescriptor], selected: Option<&str>) -> Option<String> {
    selected
        .filter(|id| models.iter().any(|model| model.id == *id))
        .or_else(|| {
            models
                .iter()
                .find(|model| model.id == "en-ru-uk")
                .map(|model| model.id.as_str())
        })
        .map(str::to_owned)
}

#[cfg(test)]
mod model_selection_tests {
    use super::{ModelDescriptor, initial_model};

    #[test]
    fn known_russian_english_model_is_default_without_overriding_user_selection() {
        let models = [
            ModelDescriptor {
                id: "en-fa".into(),
                label: "EN/FA".into(),
                languages: vec![],
            },
            ModelDescriptor {
                id: "en-ru-uk".into(),
                label: "EN/RU/UK".into(),
                languages: vec![],
            },
        ];
        assert_eq!(initial_model(&models, None).as_deref(), Some("en-ru-uk"));
        assert_eq!(
            initial_model(&models, Some("en-fa")).as_deref(),
            Some("en-fa")
        );
        assert_eq!(
            initial_model(&models, Some("deleted")).as_deref(),
            Some("en-ru-uk")
        );
        assert_eq!(initial_model(&models[..1], None), None);
    }
}
