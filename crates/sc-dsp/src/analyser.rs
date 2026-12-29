pub const FFT_SIZE: usize = 1024;
const HOP_SIZE: usize = FFT_SIZE / 2;
pub use crate::bands::{Bands, NUM_BINS};

pub struct SpectrumAnalyser {
    bands: Bands,
    ring: Vec<f32>,
    ordered: Vec<f32>,
    write: usize,
    pending: usize,
    sample_rate: f32,
    latest: Vec<f32>,
    enabled: bool,
}

impl SpectrumAnalyser {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            bands: Bands::new(),
            ring: vec![0.0; FFT_SIZE],
            ordered: vec![0.0; FFT_SIZE],
            write: 0,
            pending: 0,
            sample_rate: sample_rate.max(1) as f32,
            latest: vec![0.0; NUM_BINS],
            enabled: false,
        }
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
        if !enabled {
            self.pending = 0;
            self.latest.fill(0.0);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn push_interleaved(&mut self, samples: &[f32], channels: usize) {
        if !self.enabled || channels == 0 || samples.is_empty() {
            return;
        }
        let inv = 1.0 / channels as f32;
        for frame in samples.chunks_exact(channels) {
            let mono: f32 = frame
                .iter()
                .map(|&s| if s.is_finite() { s } else { 0.0 })
                .sum::<f32>()
                * inv;
            self.ring[self.write] = mono;
            self.write = (self.write + 1) % FFT_SIZE;
            self.pending = self.pending.saturating_add(1);
        }
    }

    pub fn take_ready_bins(&mut self) -> Option<&[f32]> {
        if !self.enabled || self.pending < HOP_SIZE {
            return None;
        }
        self.pending = 0;
        Some(self.compute_bins())
    }

    pub fn compute_bins(&mut self) -> &[f32] {
        if !self.enabled {
            return &self.latest;
        }
        let tail = FFT_SIZE - self.write;
        self.ordered[..tail].copy_from_slice(&self.ring[self.write..]);
        self.ordered[tail..].copy_from_slice(&self.ring[..self.write]);
        if Bands::is_silent(&self.ordered) {
            self.latest.fill(0.0);
        } else {
            self.bands
                .frame_into(&self.ordered, self.sample_rate, &mut self.latest);
        }
        &self.latest
    }

    pub fn reset(&mut self) {
        self.ring.fill(0.0);
        self.ordered.fill(0.0);
        self.write = 0;
        self.pending = 0;
        self.latest.fill(0.0);
    }
}
