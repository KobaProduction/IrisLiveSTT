//! Platform-independent capture normalization: interleaved PCM -> 16 kHz mono.
//! Anti-aliasing is applied before downsampling; state survives callbacks.
mod lowpass;
use lowpass::LowPass;

const TARGET_RATE: u16 = 16_000;
const MAX_CAPTURE_RATE: u32 = 192_000;
// 80 ms PCM packets keep VAD feedback responsive. The model's intrinsic
// 320 ms chunk is unchanged and remains owned by tinyasr.
const OUTPUT_CHUNK: usize = 1_280;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResampleError {
    InvalidFormat,
}

/// Diagnostic level data, never a recording of microphone samples.
#[derive(Clone, Copy, Default, Debug)]
pub struct AudioLevels {
    pub peak: f32,
    pub rms: f32,
    pub clipped: u32,
}

pub struct PcmResampler {
    channels: usize,
    channel_scale: f32,
    rate: u64,
    position: u64,
    next_clock: u64,
    previous: f32,
    have_previous: bool,
    anti_alias: Option<LowPass>,
    pending: Vec<f32>,
}

impl PcmResampler {
    /// Constructs a finite-state streaming mono reducer.
    ///
    /// # Errors
    /// Rejects zero or unsupported rate/channel configurations.
    pub fn new(sample_rate: u32, channels: u16) -> Result<Self, ResampleError> {
        if !(8_000..=MAX_CAPTURE_RATE).contains(&sample_rate) || !(1..=8).contains(&channels) {
            return Err(ResampleError::InvalidFormat);
        }
        Ok(Self {
            channels: usize::from(channels),
            channel_scale: 1.0 / f32::from(channels),
            rate: u64::from(sample_rate),
            position: 0,
            next_clock: 0,
            previous: 0.0,
            have_previous: false,
            anti_alias: LowPass::for_rate(sample_rate),
            pending: Vec::with_capacity(OUTPUT_CHUNK),
        })
    }

    /// Outputs full 80ms 16kHz mono frames, retaining partial data.
    #[must_use]
    pub fn feed(&mut self, interleaved: &[f32]) -> Vec<Vec<f32>> {
        self.feed_normalized(interleaved, |sample| sample).0
    }

    /// Converts the native sample format without an allocation on every
    /// microphone callback; reports bounded level/clipping diagnostics.
    #[must_use]
    pub fn feed_normalized<T: Copy>(
        &mut self,
        interleaved: &[T],
        normalize: impl Fn(T) -> f32,
    ) -> (Vec<Vec<f32>>, AudioLevels) {
        let mut completed = Vec::new();
        let mut levels = AudioLevels::default();
        let mut sum_squares = 0.0_f32;
        let mut frames = 0.0_f32;
        for frame in interleaved.chunks_exact(self.channels) {
            let mono = (frame.iter().copied().map(&normalize).sum::<f32>() * self.channel_scale)
                .clamp(-1.0, 1.0);
            levels.peak = levels.peak.max(mono.abs());
            levels.clipped += u32::from(mono.abs() >= 0.995);
            sum_squares = mono.mul_add(mono, sum_squares);
            frames += 1.0;
            self.feed_mono(mono, &mut completed);
        }
        if frames > 0.0 {
            levels.rms = (sum_squares / frames).sqrt();
        }
        (completed, levels)
    }

    fn feed_mono(&mut self, sample: f32, completed: &mut Vec<Vec<f32>>) {
        if let Some(filter) = &mut self.anti_alias {
            filter.push(sample);
        }
        if !self.have_previous {
            self.have_previous = true;
            self.previous = sample;
            return;
        }
        self.position += 1;
        let upper = self.position * u64::from(TARGET_RATE);
        let lower = upper - u64::from(TARGET_RATE);
        while self.next_clock <= upper {
            let offset = self.next_clock.saturating_sub(lower);
            let Ok(offset) = u16::try_from(offset) else {
                break;
            };
            let fraction = f32::from(offset) / f32::from(TARGET_RATE);
            let value = self.anti_alias.as_ref().map_or_else(
                || (sample - self.previous).mul_add(fraction, self.previous),
                |filter| {
                    let before = filter.sample(1);
                    (filter.sample(0) - before).mul_add(fraction, before)
                },
            );
            self.pending.push(value.clamp(-1.0, 1.0));
            if self.pending.len() >= OUTPUT_CHUNK {
                completed.push(std::mem::replace(
                    &mut self.pending,
                    Vec::with_capacity(OUTPUT_CHUNK),
                ));
            }
            self.next_clock += self.rate;
        }
        self.previous = sample;
    }

    #[must_use]
    pub const fn buffered_samples(&self) -> usize {
        self.pending.len()
    }
}

#[cfg(test)]
mod tests {
    use super::{PcmResampler, ResampleError};

    #[test]
    fn forty_eight_khz_stereo_reduces_to_speech_pcm() -> Result<(), ResampleError> {
        let mut resampler = PcmResampler::new(48_000, 2)?;
        let input: Vec<f32> = (0..48_000).flat_map(|_| [0.25, 0.75]).collect();
        let result = resampler.feed(&input);
        assert_eq!(result.len(), 12);
        assert!(
            result
                .iter()
                .flatten()
                .skip(100)
                .all(|sample| (*sample - 0.5).abs() < 0.002)
        );
        assert_eq!(resampler.buffered_samples(), 640);
        Ok(())
    }

    #[test]
    fn resampling_state_survives_callback_boundaries() -> Result<(), ResampleError> {
        let mut resampler = PcmResampler::new(16_000, 1)?;
        assert_eq!(resampler.feed(&vec![0.4; 4_000]).len(), 3);
        let chunks = resampler.feed(&vec![0.4; 2_000]);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].len(), 1_280);
        Ok(())
    }

    fn sine_rms(frequency: f32) -> Result<f32, ResampleError> {
        let mut resampler = PcmResampler::new(48_000, 1)?;
        let input: Vec<f32> = (0..48_000)
            .map(|i| {
                let index = f32::from(u16::try_from(i).unwrap_or_default());
                (2.0 * std::f32::consts::PI * frequency * index / 48_000.0).sin()
            })
            .collect();
        let output = resampler.feed(&input);
        let samples: Vec<_> = output.into_iter().flatten().skip(200).collect();
        let energy: f32 = samples.iter().map(|value| value * value).sum();
        let count = f32::from(u16::try_from(samples.len()).unwrap_or_default());
        Ok((energy / count).sqrt())
    }

    #[test]
    fn high_frequency_noise_does_not_alias_into_speech_band() -> Result<(), ResampleError> {
        let speech = sine_rms(1_000.0)?;
        let out_of_band = sine_rms(10_000.0)?;
        assert!(
            speech > 0.6,
            "1 kHz speech test tone was attenuated: {speech}"
        );
        assert!(
            out_of_band < 0.10,
            "10 kHz should be filtered, not aliased into 16 kHz audio: {out_of_band}"
        );
        Ok(())
    }

    #[test]
    fn streaming_must_match_single_feed_across_audio_callback_boundaries()
    -> Result<(), ResampleError> {
        let signal: Vec<f32> = (0..96_000)
            .map(|i| {
                let index = f32::from(u16::try_from(i % 60_000).unwrap_or_default());
                ((index * 0.002).sin() + (index * 0.05).cos()) * 0.25
            })
            .collect();
        let mut whole = PcmResampler::new(48_000, 1)?;
        let mut divided = PcmResampler::new(48_000, 1)?;
        let a = whole
            .feed(&signal)
            .into_iter()
            .flatten()
            .collect::<Vec<_>>();
        let b = signal
            .chunks(257)
            .flat_map(|chunk| divided.feed(chunk))
            .flatten()
            .collect::<Vec<_>>();
        assert_eq!(a.len(), b.len());
        assert!(
            a.iter()
                .zip(b)
                .all(|(left, right)| (left - right).abs() < 0.00001)
        );
        Ok(())
    }

    #[test]
    fn rejects_invalid_formats() {
        assert!(matches!(
            PcmResampler::new(0, 1),
            Err(ResampleError::InvalidFormat)
        ));
        assert!(matches!(
            PcmResampler::new(48000, 0),
            Err(ResampleError::InvalidFormat)
        ));
    }
}
