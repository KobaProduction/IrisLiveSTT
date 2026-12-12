//! Causal windowed-sinc anti-aliasing for source sample rates above 16 kHz.
//! Only computes convolution when an output sample is due (~16 kHz), not
//! for every source sample on the WASAPI/AudioRecord callback.
use std::f32::consts::PI;

const OUTPUT_RATE: f32 = 16_000.0;
const BASE_TAPS: usize = 95;
const MAX_TAPS: usize = 255;

pub(super) struct LowPass {
    coefficients: Vec<f32>,
    history: Vec<f32>,
    next: usize,
}

impl LowPass {
    pub(super) fn for_rate(rate: u32) -> Option<Self> {
        if rate <= 16_000 {
            return None;
        }
        let count = (usize::try_from(rate).ok()? * BASE_TAPS / 48_000).clamp(47, MAX_TAPS) | 1;
        // Supported capture rates fit in 18 bits. Reconstruct them exactly
        // from u16 halves instead of unchecked precision-losing casts.
        let half = u16::try_from(rate / 4).unwrap_or(u16::MAX);
        let remainder = u16::try_from(rate % 4).unwrap_or_default();
        let rate_float = f32::from(half).mul_add(4.0, f32::from(remainder));
        let cutoff = OUTPUT_RATE * 0.45 / rate_float;
        let span = f32::from(u16::try_from(count - 1).unwrap_or_default());
        let midpoint = span * 0.5;
        let mut coefficients = (0..count)
            .map(|index| {
                let index_f = f32::from(u16::try_from(index).unwrap_or_default());
                let position = index_f - midpoint;
                let ideal = if position.abs() < f32::EPSILON {
                    2.0 * cutoff
                } else {
                    (2.0 * PI * cutoff * position).sin() / (PI * position)
                };
                let window = 0.46_f32.mul_add(-(2.0 * PI * index_f / span).cos(), 0.54);
                ideal * window
            })
            .collect::<Vec<_>>();
        let sum: f32 = coefficients.iter().copied().sum();
        for coefficient in &mut coefficients {
            *coefficient /= sum;
        }
        Some(Self {
            coefficients,
            history: vec![0.0; count + 1],
            next: 0,
        })
    }

    pub(super) fn push(&mut self, sample: f32) {
        self.history[self.next] = sample;
        self.next = (self.next + 1) % self.history.len();
    }

    /// The filtered sample at the latest (delay=0) or prior (delay=1)
    /// input frame. A group delay of ~1 ms protects the Nyquist boundary.
    pub(super) fn sample(&self, delay: usize) -> f32 {
        let n = self.history.len();
        self.coefficients
            .iter()
            .enumerate()
            .fold(0.0, |sum, (tap, weight)| {
                let at = (self.next + n - 1 - delay - tap) % n;
                self.history[at].mul_add(*weight, sum)
            })
    }
}
