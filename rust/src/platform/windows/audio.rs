//! WASAPI microphone callback -> shared Rust 16kHz mono audio normalization.
//! No heavy ASR decoding or blocking I/O executes on the capture callback.
use cpal::{
    SampleFormat, Stream, StreamConfig,
    traits::{DeviceTrait, HostTrait, StreamTrait},
};
use iris_live_stt_client_core::{AudioIngress, AudioIngressSender, ClientHandle};
use iris_live_stt_domain::Owner;
use iris_live_stt_infrastructure::{AudioLevels, PcmResampler};
use std::{
    sync::mpsc::Sender,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
};

pub struct MicStream {
    stream: Option<Stream>,
    ingress: Option<AudioIngress>,
    monitor: Arc<CaptureMonitor>,
    source: AudioSourceInfo,
}

pub struct AudioSourceInfo {
    pub name: String,
    pub rate: u32,
    pub channels: u16,
    pub format: String,
}

#[derive(Default)]
pub struct CaptureMonitor {
    pub peak: AtomicU32,
    pub rms: AtomicU32,
    pub clipped: AtomicU64,
    pub dropped: AtomicU64,
    pub queued: AtomicU64,
    pub queue_peak: AtomicU64,
}

impl CaptureMonitor {
    pub fn reset(&self) {
        self.peak.store(0, Ordering::Release);
        self.rms.store(0, Ordering::Release);
        self.clipped.store(0, Ordering::Release);
        self.dropped.store(0, Ordering::Release);
        self.queued.store(0, Ordering::Release);
        self.queue_peak.store(0, Ordering::Release);
    }

    pub fn clear_levels(&self) {
        self.peak.store(0, Ordering::Release);
        self.rms.store(0, Ordering::Release);
    }
}

struct CallbackContext {
    audio: Option<AudioIngressSender>,
    generation: Arc<AtomicU64>,
    errors: Sender<String>,
    wake: Arc<dyn Fn() + Send + Sync>,
    monitor: Arc<CaptureMonitor>,
}

impl MicStream {
    pub fn device_names() -> Result<Vec<String>, String> {
        let devices = cpal::default_host()
            .input_devices()
            .map_err(|error| error.to_string())?;
        let mut names: Vec<_> = devices.filter_map(|device| device.name().ok()).collect();
        names.sort();
        names.dedup();
        Ok(names)
    }

    pub fn default_device_name() -> Result<String, String> {
        cpal::default_host()
            .default_input_device()
            .ok_or_else(|| "No default microphone device is configured".to_owned())?
            .name()
            .map_err(|error| error.to_string())
    }

    pub fn open(
        client: ClientHandle,
        generation: Arc<AtomicU64>,
        errors: Sender<String>,
        wake: Arc<dyn Fn() + Send + Sync>,
        monitor: Arc<CaptureMonitor>,
        preferred_device: Option<&str>,
        feed_asr: bool,
    ) -> Result<Self, String> {
        let device = select_input_device(preferred_device)?;
        let format = device
            .default_input_config()
            .map_err(|error| error.to_string())?;
        let rate = format.sample_rate().0;
        let channels = format.channels();
        let source = AudioSourceInfo {
            name: device.name().unwrap_or_else(|_| "Microphone".into()),
            rate,
            channels,
            format: format!("{:?}", format.sample_format()),
        };
        let config: StreamConfig = format.config();
        let resampler = PcmResampler::new(rate, channels)
            .map_err(|error| format!("Unsupported capture format: {error:?}"))?;
        let ingress = if feed_asr {
            Some(AudioIngress::spawn(client).map_err(|error| error.to_string())?)
        } else {
            None
        };
        let callback = CallbackContext {
            audio: ingress.as_ref().and_then(AudioIngress::sender),
            generation,
            errors,
            wake,
            monitor: Arc::clone(&monitor),
        };
        let stream = match format.sample_format() {
            SampleFormat::F32 => build(&device, &config, resampler, callback, |value| value)?,
            SampleFormat::I16 => build(&device, &config, resampler, callback, |value: i16| {
                f32::from(value) / 32768.0
            })?,
            SampleFormat::U16 => build(&device, &config, resampler, callback, |value: u16| {
                (f32::from(value) - 32768.0) / 32768.0
            })?,
            other => return Err(format!("Unsupported microphone sample format: {other:?}")),
        };
        stream.play().map_err(|error| error.to_string())?;
        Ok(Self {
            stream: Some(stream),
            ingress,
            monitor,
            source,
        })
    }

    pub const fn source(&self) -> &AudioSourceInfo {
        &self.source
    }

    /// Stop WASAPI first, then enqueue Pause/Finalize after the captured PCM.
    /// Never wait for `TinyASR` on the UI thread; the dispatcher owns the drain.
    pub fn finish_background(mut self, owner: Owner, pause: bool) -> Result<(), String> {
        self.stream.take();
        let mut ingress = self.ingress.take().ok_or("capture has no ASR ingress")?;
        ingress
            .detach_after(owner, pause)
            .map_err(|error| format!("Audio finalization unavailable: {error:?}"))
    }
}

impl Drop for MicStream {
    fn drop(&mut self) {
        // Stop the real-time callback first so its last packet is already in ingress.
        self.stream.take();
        if let Some(mut ingress) = self.ingress.take() {
            // Cancellation may discard future transcription, but UI teardown
            // must never join a potentially slow decoder thread.
            ingress.detach_cancel();
            self.monitor.queued.store(0, Ordering::Release);
        }
    }
}

fn select_input_device(preferred: Option<&str>) -> Result<cpal::Device, String> {
    let host = cpal::default_host();
    let Some(name) = preferred else {
        return host
            .default_input_device()
            .ok_or_else(|| "No default input device".to_owned());
    };
    host.input_devices()
        .map_err(|error| error.to_string())?
        .find(|device| device.name().as_deref() == Ok(name))
        .ok_or_else(|| format!("Selected microphone is unavailable: {name}"))
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut converter: PcmResampler,
    callback: CallbackContext,
    normalize: impl Fn(T) -> f32 + Send + Copy + 'static,
) -> Result<Stream, String>
where
    T: cpal::SizedSample + Copy + Send + 'static,
{
    let CallbackContext {
        audio,
        generation,
        errors,
        wake,
        monitor,
    } = callback;
    let error_wake = Arc::clone(&wake);
    let mut last_wake = std::time::Instant::now();
    device
        .build_input_stream(
            config,
            move |data: &[T], _| {
                let (packets, levels) = converter.feed_normalized(data, normalize);
                publish_audio(audio.as_ref(), &generation, &monitor, packets, levels);
                if last_wake.elapsed() >= std::time::Duration::from_millis(40) {
                    last_wake = std::time::Instant::now();
                    wake();
                }
            },
            move |error| {
                let _ = errors.send(error.to_string());
                error_wake();
            },
            None,
        )
        .map_err(|error| error.to_string())
}

fn publish_audio(
    audio: Option<&AudioIngressSender>,
    generation: &AtomicU64,
    monitor: &CaptureMonitor,
    packets: Vec<Vec<f32>>,
    levels: AudioLevels,
) -> usize {
    monitor.peak.store(levels.peak.to_bits(), Ordering::Release);
    monitor.rms.store(levels.rms.to_bits(), Ordering::Release);
    monitor
        .clipped
        .fetch_add(u64::from(levels.clipped), Ordering::Relaxed);
    let mut accepted = 0;
    if let Some(audio) = audio {
        for chunk in packets {
            if audio
                .send(generation.load(Ordering::Acquire), chunk)
                .is_err()
            {
                // The unbounded ingress channel should only close after capture stops.
                monitor.dropped.fetch_add(1, Ordering::Relaxed);
            } else {
                accepted += 1;
                monitor
                    .queued
                    .store(audio.pending_packets(), Ordering::Release);
                monitor
                    .queue_peak
                    .fetch_max(audio.high_water_packets(), Ordering::Relaxed);
            }
        }
    }
    accepted
}

#[cfg(test)]
mod tests {
    use super::{DeviceTrait, HostTrait, SampleFormat, Stream, StreamConfig, StreamTrait};
    use iris_live_stt_client_core::ClientHandle;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
        time::Duration,
    };

    fn probe<T: cpal::SizedSample + Send + 'static>(
        device: &cpal::Device,
        config: &StreamConfig,
        frames: Arc<AtomicU64>,
        errors: Arc<AtomicU64>,
    ) -> Result<Stream, String> {
        device
            .build_input_stream(
                config,
                move |data: &[T], _| {
                    frames.fetch_add(data.len() as u64, Ordering::Relaxed);
                },
                move |_| {
                    errors.fetch_add(1, Ordering::Relaxed);
                },
                None,
            )
            .map_err(|error| error.to_string())
    }

    fn test_client(pushes: Arc<AtomicU64>) -> Result<ClientHandle, String> {
        use iris_live_stt_application::{
            ModelDescriptor, PortError, SettingsPort, SpeechApplication, SpeechEvent, SpeechPort,
        };
        use iris_live_stt_domain::{language::LanguageTag, settings::Settings};

        struct TestEngine(Arc<AtomicU64>);
        impl SpeechPort for TestEngine {
            fn models(&self) -> Result<Vec<ModelDescriptor>, PortError> {
                let language = LanguageTag::parse("en")
                    .map_err(|error| PortError::new(format!("{error:?}")))?;
                Ok(vec![ModelDescriptor {
                    id: "en-ru-uk".into(),
                    label: "Test".into(),
                    languages: vec![language],
                }])
            }
            fn languages(&self, _: &str) -> Result<Vec<LanguageTag>, PortError> {
                let language = LanguageTag::parse("en")
                    .map_err(|error| PortError::new(format!("{error:?}")))?;
                Ok(vec![language])
            }
            fn start(
                &mut self,
                _: &str,
                _: &iris_live_stt_domain::language::LanguageSelection,
            ) -> Result<(), PortError> {
                Ok(())
            }
            fn push(&mut self, _: &[f32]) -> Result<Vec<SpeechEvent>, PortError> {
                self.0.fetch_add(1, Ordering::Release);
                Ok(Vec::new())
            }
            fn finish(&mut self) -> Result<Vec<SpeechEvent>, PortError> {
                Ok(Vec::new())
            }
            fn clear_segment(&mut self) -> Result<(), PortError> {
                Ok(())
            }
        }
        struct MemorySettings;
        impl SettingsPort for MemorySettings {
            fn load(&self) -> Result<Settings, PortError> {
                Ok(Settings::default())
            }
            fn save(&mut self, _: &Settings) -> Result<(), PortError> {
                Ok(())
            }
        }

        let app = SpeechApplication::new(Box::new(TestEngine(pushes)), Box::new(MemorySettings))
            .map_err(|error| error.detail)?;
        ClientHandle::spawn(app).map_err(|error| error.to_string())
    }

    #[test]
    fn preview_updates_levels_without_sending_pcm_to_the_asr_session() -> Result<(), String> {
        use super::{CaptureMonitor, publish_audio};
        use iris_live_stt_infrastructure::AudioLevels;

        let pushes = Arc::new(AtomicU64::new(0));
        let client = test_client(pushes.clone())?;
        let monitor = CaptureMonitor::default();
        let dispatched = publish_audio(
            None,
            &AtomicU64::new(0),
            &monitor,
            vec![vec![0.25; 1_280]],
            AudioLevels {
                peak: 0.5,
                rms: 0.3535,
                clipped: 2,
            },
        );
        assert_eq!(dispatched, 0, "preview must not enqueue PCM to ASR");
        let snapshot = client.snapshot().ok_or("ASR snapshot unavailable")?;
        assert_eq!(snapshot.phase, iris_live_stt_domain::Phase::Idle);
        assert!(snapshot.last_error.is_none());
        assert!((f32::from_bits(monitor.peak.load(Ordering::Acquire)) - 0.5).abs() < 0.001);
        assert!((f32::from_bits(monitor.rms.load(Ordering::Acquire)) - 0.3535).abs() < 0.001);
        assert_eq!(monitor.clipped.load(Ordering::Relaxed), 2);
        assert_eq!(monitor.dropped.load(Ordering::Relaxed), 0);
        assert_eq!(monitor.queued.load(Ordering::Relaxed), 0);
        assert_eq!(pushes.load(Ordering::Acquire), 0);
        client.shutdown();
        Ok(())
    }

    #[test]
    fn recognition_capture_dispatches_pcm_to_the_asr_worker() -> Result<(), String> {
        use super::{AudioIngress, CaptureMonitor, publish_audio};
        use iris_live_stt_application::Intent;
        use iris_live_stt_domain::{Owner, Phase};
        use iris_live_stt_infrastructure::AudioLevels;
        use std::time::Instant;

        let pushes = Arc::new(AtomicU64::new(0));
        let client = test_client(pushes.clone())?;
        client
            .send(Intent::Start(Owner::ActivityLive))
            .map_err(|error| format!("ASR start rejected: {error:?}"))?;
        let started = Instant::now();
        loop {
            let snapshot = client.snapshot().ok_or("ASR snapshot unavailable")?;
            if snapshot.phase == Phase::Capturing(Owner::ActivityLive) {
                break;
            }
            if let Some(problem) = snapshot.last_error {
                return Err(problem);
            }
            if started.elapsed() >= Duration::from_secs(2) {
                return Err("ASR worker did not enter the capture phase".into());
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let monitor = CaptureMonitor::default();
        let mut ingress = AudioIngress::spawn(client.clone()).map_err(|error| error.to_string())?;
        let sender = ingress.sender().ok_or("audio ingress already closed")?;
        let dispatched = publish_audio(
            Some(&sender),
            &AtomicU64::new(0),
            &monitor,
            vec![vec![0.25; 1_280]],
            AudioLevels {
                peak: 0.25,
                rms: 0.25,
                clipped: 0,
            },
        );
        assert_eq!(dispatched, 1, "recognition capture must enqueue PCM");
        // One 80 ms callback is smaller than the 320 ms model batch. The
        // remaining PCM is dispatched when capture is closed, not immediately.
        drop(sender);
        assert_eq!(ingress.finish(), 0, "audio ingress rejected a packet");
        let deadline = Instant::now() + Duration::from_secs(2);
        while pushes.load(Ordering::Acquire) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(
            pushes.load(Ordering::Acquire),
            1,
            "ASR worker did not consume the PCM packet"
        );
        client.shutdown();
        Ok(())
    }

    #[test]
    #[ignore = "requires physical Windows microphone access"]
    fn live_wasapi_input_receives_samples_without_recording_audio() -> Result<(), String> {
        let device = cpal::default_host()
            .default_input_device()
            .ok_or("No default Windows microphone device")?;
        let format = device
            .default_input_config()
            .map_err(|error| error.to_string())?;
        let counter = Arc::new(AtomicU64::new(0));
        let errors = Arc::new(AtomicU64::new(0));
        let config = format.config();
        let stream = match format.sample_format() {
            SampleFormat::F32 => probe::<f32>(&device, &config, counter.clone(), errors.clone())?,
            SampleFormat::I16 => probe::<i16>(&device, &config, counter.clone(), errors.clone())?,
            SampleFormat::U16 => probe::<u16>(&device, &config, counter.clone(), errors.clone())?,
            other => return Err(format!("Unsupported test sample format: {other:?}")),
        };
        stream.play().map_err(|error| error.to_string())?;
        std::thread::sleep(Duration::from_secs(2));
        let received = counter.load(Ordering::Relaxed);
        if received == 0 {
            return Err("The default microphone delivered zero samples".into());
        }
        if errors.load(Ordering::Relaxed) != 0 {
            return Err("The default microphone reported an asynchronous capture error".into());
        }
        Ok(())
    }
}
