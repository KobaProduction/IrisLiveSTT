//! Platform-independent capture normalization: interleaved PCM -> 16 kHz mono.
//! Uses linear interpolation, not a Fourier transform; always bounded memory.
const TARGET_RATE: u16 = 16_000;
const MAX_CAPTURE_RATE: u32 = 192_000;
const OUTPUT_CHUNK: usize = 5_120;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ResampleError {
    InvalidFormat,
}

pub struct PcmResampler {
    channels: usize,
    channel_scale: f32,
    rate: u64,
    position: u64,
    next_clock: u64,
    previous: f32,
    have_previous: bool,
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
            pending: Vec::with_capacity(OUTPUT_CHUNK),
        })
    }

    /// Outputs full 320ms 16kHz mono frames, retaining partial data.
    #[must_use]
    pub fn feed(&mut self, interleaved: &[f32]) -> Vec<Vec<f32>> {
        let mut completed = Vec::new();
        for frame in interleaved.chunks_exact(self.channels) {
            let mono = (frame.iter().copied().sum::<f32>() * self.channel_scale).clamp(-1.0, 1.0);
            self.feed_mono(mono, &mut completed);
        }
        completed
    }

    fn feed_mono(&mut self, sample: f32, completed: &mut Vec<Vec<f32>>) {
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
            let value = (sample - self.previous).mul_add(fraction, self.previous);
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
        assert_eq!(result.len(), 3);
        assert!(
            result
                .iter()
                .flatten()
                .all(|sample| (*sample - 0.5).abs() < 0.0001)
        );
        assert_eq!(resampler.buffered_samples(), 640);
        Ok(())
    }

    #[test]
    fn resampling_state_survives_callback_boundaries() -> Result<(), ResampleError> {
        let mut resampler = PcmResampler::new(16_000, 1)?;
        assert!(resampler.feed(&vec![0.4; 4_000]).is_empty());
        let chunks = resampler.feed(&vec![0.4; 2_000]);
        assert_eq!(chunks.len(), 1);
        assert_eq!(chunks[0].len(), 5_120);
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
