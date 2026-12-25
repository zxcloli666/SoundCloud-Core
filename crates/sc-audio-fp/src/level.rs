use std::f32::consts::PI;
use std::sync::Arc;

use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};

use crate::resample::{TARGET_SAMPLE_RATE, sanitize_sample};

pub const LEVEL_BANDS: usize = 32;
pub const LEVEL_FRAME_BYTES: usize = (LEVEL_BANDS + 1) * 4;

const FFT_SIZE: usize = 1024;
const MIN_HZ: f32 = 60.0;
const MAX_HZ: f32 = 7_500.0;
const ATTACK: f32 = 0.55;
const RELEASE: f32 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelFrame {
    pub bands: [f32; LEVEL_BANDS],
    pub rms: f32,
}

impl Default for LevelFrame {
    fn default() -> Self {
        Self {
            bands: [0.0; LEVEL_BANDS],
            rms: 0.0,
        }
    }
}

impl LevelFrame {
    pub fn to_le_bytes(&self) -> [u8; LEVEL_FRAME_BYTES] {
        let mut out = [0u8; LEVEL_FRAME_BYTES];
        for (i, band) in self.bands.iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&band.to_le_bytes());
        }
        out[LEVEL_BANDS * 4..].copy_from_slice(&self.rms.to_le_bytes());
        out
    }

    pub fn from_le_bytes(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != LEVEL_FRAME_BYTES {
            return None;
        }
        let mut bands = [0.0_f32; LEVEL_BANDS];
        for (i, slot) in bands.iter_mut().enumerate() {
            let off = i * 4;
            *slot =
                f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        }
        let off = LEVEL_BANDS * 4;
        let rms = f32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
        Some(Self { bands, rms })
    }
}

pub struct LevelMeter {
    fft: Arc<dyn Fft<f32>>,
    window: [f32; FFT_SIZE],
    buf: Vec<Complex<f32>>,
    scratch: Vec<Complex<f32>>,
    ring: [f32; FFT_SIZE],
    ring_pos: usize,
    band_ranges: [(usize, usize); LEVEL_BANDS],
    current: LevelFrame,
}

impl Default for LevelMeter {
    fn default() -> Self {
        Self::new()
    }
}

impl LevelMeter {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        let scratch_len = fft.get_inplace_scratch_len();
        Self {
            fft,
            window: hann_window(),
            buf: vec![Complex::new(0.0, 0.0); FFT_SIZE],
            scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            ring: [0.0; FFT_SIZE],
            ring_pos: 0,
            band_ranges: build_band_ranges(),
            current: LevelFrame::default(),
        }
    }

    pub fn push(&mut self, samples_16k: &[f32]) -> LevelFrame {
        if samples_16k.is_empty() {
            return self.current;
        }
        let mut sum_sq = 0.0_f64;
        for &raw in samples_16k {
            let s = sanitize_sample(raw);
            sum_sq += (s as f64) * (s as f64);
            self.ring[self.ring_pos] = s;
            self.ring_pos = (self.ring_pos + 1) % FFT_SIZE;
        }
        let rms_raw = (sum_sq / samples_16k.len() as f64).sqrt() as f32;
        let rms_norm = ((rms_raw * 3.2).min(1.0)).powf(0.75);
        self.current.rms = smooth(self.current.rms, rms_norm);

        let tail = FFT_SIZE - self.ring_pos;
        for i in 0..tail {
            self.buf[i] = Complex::new(self.ring[self.ring_pos + i] * self.window[i], 0.0);
        }
        for i in 0..self.ring_pos {
            self.buf[tail + i] = Complex::new(self.ring[i] * self.window[tail + i], 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);

        let norm_div = (FFT_SIZE as f32) * 0.25;
        for (i, &(start, end)) in self.band_ranges.iter().enumerate() {
            let mut peak = 0.0_f32;
            for bin in &self.buf[start..end] {
                let mag = bin.re.hypot(bin.im) / norm_div;
                if mag > peak {
                    peak = mag;
                }
            }
            let db = 20.0 * (peak.max(1e-5)).log10();
            let target = ((db + 64.0) / 60.0).clamp(0.0, 1.0);
            self.current.bands[i] = smooth(self.current.bands[i], target);
        }

        self.current
    }

    pub fn current(&self) -> LevelFrame {
        self.current
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ring_pos = 0;
        self.current = LevelFrame::default();
    }
}

fn smooth(prev: f32, next: f32) -> f32 {
    let alpha = if next > prev { ATTACK } else { RELEASE };
    (prev + (next - prev) * alpha).clamp(0.0, 1.0)
}

fn hann_window() -> [f32; FFT_SIZE] {
    let mut win = [0.0_f32; FFT_SIZE];
    let scale = 2.0 * PI / FFT_SIZE as f32;
    for (n, slot) in win.iter_mut().enumerate() {
        *slot = 0.5 * (1.0 - (scale * n as f32).cos());
    }
    win
}

fn build_band_ranges() -> [(usize, usize); LEVEL_BANDS] {
    let bin_hz = TARGET_SAMPLE_RATE as f32 / FFT_SIZE as f32;
    let ratio = (MAX_HZ / MIN_HZ).powf(1.0 / LEVEL_BANDS as f32);
    let max_bin = FFT_SIZE / 2;
    let mut ranges = [(1usize, 2usize); LEVEL_BANDS];
    for (i, slot) in ranges.iter_mut().enumerate() {
        let lo_hz = MIN_HZ * ratio.powi(i as i32);
        let hi_hz = MIN_HZ * ratio.powi(i as i32 + 1);
        let start = ((lo_hz / bin_hz).floor() as usize).clamp(1, max_bin - 1);
        let end = ((hi_hz / bin_hz).ceil() as usize).clamp(start + 1, max_bin);
        *slot = (start, end);
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_and_decodes_level_frame_bytes() {
        let mut meter = LevelMeter::new();
        let tone: Vec<f32> = (0..2048)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / TARGET_SAMPLE_RATE as f32).sin() * 0.6)
            .collect();
        let frame = meter.push(&tone);
        assert!(frame.rms > 0.2);
        assert!(frame.bands.iter().any(|&b| b > 0.3));

        let bytes = frame.to_le_bytes();
        assert_eq!(bytes.len(), LEVEL_FRAME_BYTES);
        let decoded = LevelFrame::from_le_bytes(&bytes).unwrap();
        assert_eq!(decoded, frame);
    }
}
