//! Real client worker with fake ports, no JNI, audio device or UI.
use crate::ClientHandle;
use iris_live_stt_application::{
    Intent, ModelDescriptor, PortError, SettingsPort, SpeechApplication, SpeechEvent, SpeechPort,
};
use iris_live_stt_domain::{
    Owner, Phase,
    language::{LanguageSelection, LanguageTag},
    settings::Settings,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

struct Decoder {
    running: bool,
}

impl SpeechPort for Decoder {
    fn models(&self) -> Result<Vec<ModelDescriptor>, PortError> {
        let language =
            LanguageTag::parse("ru").map_err(|error| PortError::new(format!("{error:?}")))?;
        Ok(vec![ModelDescriptor {
            id: "test".into(),
            label: "Test".into(),
            languages: vec![language],
        }])
    }
    fn languages(&self, _: &str) -> Result<Vec<LanguageTag>, PortError> {
        self.models().map(|models| models[0].languages.clone())
    }
    fn start(&mut self, _: &str, _: &LanguageSelection) -> Result<(), PortError> {
        self.running = true;
        Ok(())
    }
    fn push(&mut self, _: &[f32]) -> Result<Vec<SpeechEvent>, PortError> {
        if !self.running {
            return Err(PortError::new("Not recording"));
        }
        Ok(vec![SpeechEvent::Final("проверка".into())])
    }
    fn finish(&mut self) -> Result<Vec<SpeechEvent>, PortError> {
        self.running = false;
        Ok(Vec::new())
    }
    fn clear_segment(&mut self) -> Result<(), PortError> {
        Ok(())
    }
}

struct SettingsMemory;
impl SettingsPort for SettingsMemory {
    fn load(&self) -> Result<Settings, PortError> {
        Ok(Settings::default())
    }
    fn save(&mut self, _: &Settings) -> Result<(), PortError> {
        Ok(())
    }
}

fn await_change(rx: &mpsc::Receiver<()>) -> Result<(), String> {
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|error| error.to_string())
}

#[test]
fn core_dispatch_notifies_ui_and_maintains_single_owner() -> Result<(), String> {
    let app = SpeechApplication::new(
        Box::new(Decoder { running: false }),
        Box::new(SettingsMemory),
    )
    .map_err(|error| error.detail)?;
    let client = ClientHandle::spawn(app).map_err(|error| error.to_string())?;
    let (tx, rx) = mpsc::channel();
    let subscriber = client
        .subscribe(Arc::new(move || {
            let _ = tx.send(());
        }))
        .map_err(|error| format!("{error:?}"))?;
    client
        .send(Intent::SelectModel("test".into()))
        .map_err(|error| format!("{error:?}"))?;
    await_change(&rx)?;
    client
        .send(Intent::Start(Owner::VoiceKeyboard))
        .map_err(|error| format!("{error:?}"))?;
    await_change(&rx)?;
    let snapshot = client.snapshot().ok_or("No client snapshot")?;
    assert_eq!(snapshot.phase, Phase::Capturing(Owner::VoiceKeyboard));
    client
        .send(Intent::Audio {
            generation: snapshot.transcript.generation(),
            pcm: vec![0.1; 320],
        })
        .map_err(|error| format!("{error:?}"))?;
    await_change(&rx)?;
    assert_eq!(
        client
            .snapshot()
            .ok_or("No snapshot")?
            .transcript
            .committed(),
        "проверка"
    );
    client
        .send(Intent::Stop(Owner::VoiceKeyboard))
        .map_err(|error| format!("{error:?}"))?;
    await_change(&rx)?;
    assert_eq!(client.snapshot().ok_or("No snapshot")?.phase, Phase::Idle);
    client.unsubscribe(subscriber);
    client.shutdown();
    Ok(())
}
