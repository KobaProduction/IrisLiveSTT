//! Real client worker with fake ports, no JNI, audio device or UI.
use crate::{AudioIngress, ClientHandle};
use iris_live_stt_application::{
    Intent, ModelDescriptor, PortError, SettingsPort, SpeechApplication, SpeechEvent, SpeechPort,
};
use iris_live_stt_domain::{
    Owner, Phase,
    language::{LanguageSelection, LanguageTag},
    settings::Settings,
};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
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

struct RecordingDecoder {
    running: bool,
    received: Arc<Mutex<Vec<f32>>>,
    starts: Arc<Mutex<u32>>,
    finishes: Arc<Mutex<u32>>,
    stall: Arc<AtomicBool>,
}

impl SpeechPort for RecordingDecoder {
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
        *self
            .starts
            .lock()
            .map_err(|_| PortError::new("start counter poisoned"))? += 1;
        Ok(())
    }

    fn push(&mut self, pcm: &[f32]) -> Result<Vec<SpeechEvent>, PortError> {
        if !self.running {
            return Err(PortError::new("Not recording"));
        }
        while self.stall.load(Ordering::Acquire) {
            thread::sleep(Duration::from_millis(5));
        }
        let mut received = self
            .received
            .lock()
            .map_err(|_| PortError::new("audio order poisoned"))?;
        for chunk in pcm.chunks_exact(320) {
            if let Some(first) = chunk.first() {
                received.push(*first);
            }
        }
        drop(received);
        thread::sleep(Duration::from_millis(2));
        Ok(Vec::new())
    }

    fn finish(&mut self) -> Result<Vec<SpeechEvent>, PortError> {
        self.running = false;
        *self
            .finishes
            .lock()
            .map_err(|_| PortError::new("finish counter poisoned"))? += 1;
        Ok(Vec::new())
    }

    fn clear_segment(&mut self) -> Result<(), PortError> {
        Ok(())
    }
}

fn start_activity_live(
    client: &ClientHandle,
    notifications: &mpsc::Receiver<()>,
) -> Result<u64, String> {
    client
        .send(Intent::Start(Owner::ActivityLive))
        .map_err(|error| format!("{error:?}"))?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let snapshot = client.snapshot().ok_or("missing start snapshot")?;
        if snapshot.phase == Phase::Capturing(Owner::ActivityLive) {
            return Ok(snapshot.transcript.generation());
        }
        if Instant::now() >= deadline {
            return Err(format!("recognizer did not start: {:?}", snapshot.phase));
        }
        let _ = notifications.recv_timeout(Duration::from_millis(20));
    }
}

fn await_idle(client: &ClientHandle, notifications: &mpsc::Receiver<()>) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if client
            .snapshot()
            .is_some_and(|snapshot| snapshot.phase == Phase::Idle)
        {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err("finalization did not follow the audio queue".into());
        }
        let _ = notifications.recv_timeout(Duration::from_millis(20));
    }
}

#[test]
fn audio_ingress_preserves_every_chunk_and_orders_finalize_after_the_tail() -> Result<(), String> {
    const CHUNKS: u32 = 515; // deliberately leaves a 3-packet partial batch for Finalize
    let received = Arc::new(Mutex::new(Vec::new()));
    let starts = Arc::new(Mutex::new(0));
    let finishes = Arc::new(Mutex::new(0));
    let stall = Arc::new(AtomicBool::new(true));
    let app = SpeechApplication::new(
        Box::new(RecordingDecoder {
            running: false,
            received: Arc::clone(&received),
            starts: Arc::clone(&starts),
            finishes: Arc::clone(&finishes),
            stall: Arc::clone(&stall),
        }),
        Box::new(SettingsMemory),
    )
    .map_err(|error| error.detail)?;
    let client = ClientHandle::spawn(app).map_err(|error| error.to_string())?;
    let (notify_tx, notify_rx) = mpsc::channel();
    let subscriber = client
        .subscribe(Arc::new(move || {
            let _ = notify_tx.send(());
        }))
        .map_err(|error| format!("{error:?}"))?;
    client
        .send(Intent::SelectModel("test".into()))
        .map_err(|error| format!("{error:?}"))?;
    await_change(&notify_rx)?;
    let generation = start_activity_live(&client, &notify_rx)?;

    let mut ingress = AudioIngress::spawn(client.clone()).map_err(|error| error.to_string())?;
    let sender = ingress.sender().ok_or("audio ingress unavailable")?;
    for sequence in 0..CHUNKS {
        let sequence = u16::try_from(sequence).map_err(|_| "test sequence overflow")?;
        sender
            .send(generation, vec![f32::from(sequence) / 1024.0; 320])
            .map_err(|_| "audio ingress closed before accepting a packet")?;
    }
    drop(sender);
    let detach_started = Instant::now();
    ingress
        .detach_after(Owner::ActivityLive, false)
        .map_err(|error| format!("detached finalization failed: {error:?}"))?;
    // The decoder is deliberately stalled, yet scheduling Stop must not wait
    // for the pending model work on the calling/UI thread.
    let detached_quickly = detach_started.elapsed() < Duration::from_secs(1);
    stall.store(false, Ordering::Release);
    assert!(detached_quickly, "Stop blocked on a slow decoder");

    await_idle(&client, &notify_rx)?;
    let actual = received.lock().map_err(|_| "audio order poisoned")?.clone();
    assert_eq!(
        actual,
        (0..CHUNKS)
            .map(|sequence| f32::from(u16::try_from(sequence).unwrap_or_default()) / 1024.0)
            .collect::<Vec<_>>(),
        "PCM chunks were dropped, duplicated or reordered"
    );
    assert_eq!(
        *starts.lock().map_err(|_| "start counter poisoned")?,
        1,
        "native session restarted during continuous capture"
    );
    assert_eq!(
        *finishes.lock().map_err(|_| "finish counter poisoned")?,
        1,
        "native session did not finish exactly once"
    );
    client.unsubscribe(subscriber);
    client.shutdown();
    Ok(())
}
