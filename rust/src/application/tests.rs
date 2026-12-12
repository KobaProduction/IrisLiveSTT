use std::sync::{Arc, Mutex};

use iris_live_stt_domain::{
    Owner, Phase,
    language::{LanguageSelection, LanguageTag},
    settings::{Appearance, Settings},
};

use crate::{
    Intent, ModelDescriptor, PortError, SettingsPort, SpeechApplication, SpeechEvent, SpeechPort,
};

#[derive(Default)]
struct Statistics {
    starts: usize,
    pushes: usize,
    finishes: usize,
    clear_segments: usize,
    saves: usize,
}

struct ModelFake {
    stats: Arc<Mutex<Statistics>>,
    active: bool,
    final_on_finish: bool,
}

impl SpeechPort for ModelFake {
    fn models(&self) -> Result<Vec<ModelDescriptor>, PortError> {
        let ru = LanguageTag::parse("ru").map_err(|error| PortError::new(format!("{error:?}")))?;
        let en = LanguageTag::parse("en").map_err(|error| PortError::new(format!("{error:?}")))?;
        Ok(vec![ModelDescriptor {
            id: "multilingual".into(),
            label: "RU/EN".into(),
            languages: vec![ru, en],
        }])
    }

    fn languages(&self, model: &str) -> Result<Vec<LanguageTag>, PortError> {
        self.models()?
            .into_iter()
            .find(|item| item.id == model)
            .map(|item| item.languages)
            .ok_or_else(|| PortError::new("Missing model"))
    }

    fn start(&mut self, model: &str, _: &LanguageSelection) -> Result<(), PortError> {
        if self.active || model != "multilingual" {
            return Err(PortError::new("Invalid model start"));
        }
        self.active = true;
        if let Ok(mut stats) = self.stats.lock() {
            stats.starts += 1;
        }
        Ok(())
    }

    fn push(&mut self, pcm: &[f32]) -> Result<Vec<SpeechEvent>, PortError> {
        if !self.active {
            return Err(PortError::new("Inactive decoder"));
        }
        if let Ok(mut stats) = self.stats.lock() {
            stats.pushes += 1;
        }
        if pcm.first().copied() == Some(0.5) {
            Ok(vec![SpeechEvent::Final("Привет".into())])
        } else {
            Ok(vec![SpeechEvent::Partial("текст".into())])
        }
    }

    fn finish(&mut self) -> Result<Vec<SpeechEvent>, PortError> {
        self.active = false;
        if let Ok(mut stats) = self.stats.lock() {
            stats.finishes += 1;
        }
        if self.final_on_finish {
            Ok(vec![SpeechEvent::Final("Готово".into())])
        } else {
            Ok(vec![])
        }
    }

    fn clear_segment(&mut self) -> Result<(), PortError> {
        if let Ok(mut stats) = self.stats.lock() {
            stats.clear_segments += 1;
        }
        Ok(())
    }
}

struct SettingsFake {
    stats: Arc<Mutex<Statistics>>,
    fail_saves: bool,
}

impl SettingsPort for SettingsFake {
    fn load(&self) -> Result<Settings, PortError> {
        Ok(Settings::default())
    }
    fn save(&mut self, _settings: &Settings) -> Result<(), PortError> {
        if self.fail_saves {
            return Err(PortError::new("Disk full"));
        }
        if let Ok(mut stats) = self.stats.lock() {
            stats.saves += 1;
        }
        Ok(())
    }
}

type TestFixture = (SpeechApplication, Arc<Mutex<Statistics>>);
fn fixture(fail_saves: bool) -> Result<TestFixture, String> {
    fixture_with_final(fail_saves, false)
}

fn fixture_with_final(fail_saves: bool, final_on_finish: bool) -> Result<TestFixture, String> {
    let stats = Arc::new(Mutex::new(Statistics::default()));
    let application = SpeechApplication::new(
        Box::new(ModelFake {
            stats: stats.clone(),
            active: false,
            final_on_finish,
        }),
        Box::new(SettingsFake {
            stats: stats.clone(),
            fail_saves,
        }),
    )
    .map_err(|error| error.detail)?;
    Ok((application, stats))
}

#[test]
fn stop_finalizes_last_words_before_releasing_session() -> Result<(), String> {
    let (mut app, _) = fixture_with_final(false, true)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    let snapshot = app.snapshot();
    assert_eq!(snapshot.phase, Phase::Idle);
    assert_eq!(snapshot.transcript.committed(), "Готово");
    Ok(())
}

#[test]
fn initial_screen_is_truthful_and_requires_selected_model() -> Result<(), String> {
    let (mut app, stats) = fixture(false)?;
    assert_eq!(app.snapshot().phase, Phase::Idle);
    assert_eq!(app.snapshot().models.len(), 1);
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Idle);
    assert!(app.snapshot().last_error.is_some());
    let count = stats.lock().map_err(|error| error.to_string())?.starts;
    assert_eq!(count, 0);
    Ok(())
}

#[test]
fn speaker_runs_and_transcript_clear_rejects_stale_pcm() -> Result<(), String> {
    let (mut app, stats) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Capturing(Owner::VoiceKeyboard));
    app.dispatch(Intent::Audio {
        generation: 0,
        pcm: vec![0.5],
    });
    assert_eq!(app.snapshot().transcript.committed(), "Привет");
    app.dispatch(Intent::ClearTranscript);
    assert!(app.snapshot().transcript.is_empty());
    app.dispatch(Intent::Audio {
        generation: 0,
        pcm: vec![0.5],
    });
    assert!(app.snapshot().transcript.is_empty());
    app.dispatch(Intent::Audio {
        generation: 1,
        pcm: vec![0.5],
    });
    assert_eq!(app.snapshot().transcript.committed(), "Привет");
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Idle);
    let guard = stats.lock().map_err(|error| error.to_string())?;
    assert_eq!(guard.pushes, 2);
    assert_eq!(guard.clear_segments, 1);
    assert_eq!(guard.finishes, 1);
    drop(guard);
    Ok(())
}

#[test]
fn paused_voice_session_can_edit_model_languages_before_resume() -> Result<(), String> {
    let (mut app, _) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    app.dispatch(Intent::Pause(Owner::VoiceKeyboard));
    let ru = LanguageTag::parse("ru").map_err(|error| format!("{error:?}"))?;
    app.dispatch(Intent::SetLanguages(LanguageSelection::Manual(vec![
        ru.clone(),
    ])));
    assert!(app.snapshot().last_error.is_none());
    app.dispatch(Intent::Resume(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Capturing(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().settings.language_selection.selected(), &[ru]);
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    Ok(())
}

#[test]
fn pause_resume_does_not_transfer_microphone_ownership() -> Result<(), String> {
    let (mut app, stats) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    app.dispatch(Intent::Audio {
        generation: 0,
        pcm: vec![0.4],
    });
    assert_eq!(app.snapshot().transcript.partial(), "текст");
    app.dispatch(Intent::Pause(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Paused(Owner::VoiceKeyboard));
    assert!(app.snapshot().transcript.partial().is_empty());
    app.dispatch(Intent::Start(Owner::ActivityLive));
    assert_eq!(app.snapshot().phase, Phase::Paused(Owner::VoiceKeyboard));
    app.dispatch(Intent::Resume(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Capturing(Owner::VoiceKeyboard));
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    assert_eq!(app.snapshot().phase, Phase::Idle);
    let guard = stats.lock().map_err(|error| error.to_string())?;
    assert_eq!(guard.starts, 2);
    drop(guard);
    Ok(())
}

#[test]
fn stale_wasapi_audio_after_pause_and_stop_is_not_an_error() -> Result<(), String> {
    let (mut app, stats) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    let generation = app.snapshot().transcript.generation();
    app.dispatch(Intent::Pause(Owner::VoiceKeyboard));
    app.dispatch(Intent::Audio {
        generation,
        pcm: vec![0.4],
    });
    assert_eq!(app.snapshot().phase, Phase::Paused(Owner::VoiceKeyboard));
    assert!(app.snapshot().last_error.is_none());
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    app.dispatch(Intent::Audio {
        generation,
        pcm: vec![0.4],
    });
    assert_eq!(app.snapshot().phase, Phase::Idle);
    assert!(app.snapshot().last_error.is_none());
    assert_eq!(stats.lock().map_err(|error| error.to_string())?.pushes, 0);
    Ok(())
}

#[test]
fn repeated_silent_hypotheses_do_not_trigger_gui_revisions() -> Result<(), String> {
    let (mut app, _) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    app.dispatch(Intent::Start(Owner::VoiceKeyboard));
    let generation = app.snapshot().transcript.generation();
    app.dispatch(Intent::Audio {
        generation,
        pcm: vec![0.4],
    });
    let changed = app.revision();
    app.dispatch(Intent::Audio {
        generation,
        pcm: vec![0.4],
    });
    assert_eq!(app.revision(), changed);
    app.dispatch(Intent::Stop(Owner::VoiceKeyboard));
    assert!(app.revision() > changed);
    Ok(())
}

#[test]
fn recognition_language_setting_is_stored_for_selected_model() -> Result<(), String> {
    let (mut app, _) = fixture(false)?;
    app.dispatch(Intent::SelectModel("multilingual".into()));
    let ru = LanguageTag::parse("ru").map_err(|error| format!("{error:?}"))?;
    app.dispatch(Intent::SetLanguages(LanguageSelection::Manual(vec![
        ru.clone(),
    ])));
    assert!(app.snapshot().last_error.is_none());
    assert_eq!(
        app.snapshot().settings.model_languages["multilingual"].selected(),
        &[ru]
    );
    Ok(())
}

#[test]
fn rejected_settings_write_does_not_change_live_configuration() -> Result<(), String> {
    let (mut app, _) = fixture(true)?;
    app.dispatch(Intent::SetAppearance(Appearance::Light));
    assert_eq!(app.snapshot().settings.appearance, Appearance::System);
    assert_eq!(app.snapshot().last_error.as_deref(), Some("Disk full"));
    Ok(())
}
