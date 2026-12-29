use signalsmith_stretch::Stretch;

use crate::types::frames_for_ms;

const TONALITY_LIMIT_HZ: f32 = 8000.0;
const SCRATCH_FRAMES: usize = 4096;
const FADE_MS: f64 = 15.0;
const BYPASS_BELOW: f32 = 1e-4;

fn is_unity(ratio: f32) -> bool {
    (ratio - 1.0).abs() < 1e-3
}

pub struct PitchProcessor {
    channels: usize,
    sample_rate: u32,
    tonality_limit: f32,
    ratio: f32,
    stretch_ratio: f32,
    enabled: bool,
    wet: f32,
    fade_step: f32,
    stretch: Option<Stretch>,
    scratch: Vec<f32>,
}

impl PitchProcessor {
    pub fn new(channels: usize, sample_rate: u32) -> Self {
        let rate = sample_rate.max(1);
        let ch = channels.max(1);
        Self {
            channels: ch,
            sample_rate: rate,
            tonality_limit: TONALITY_LIMIT_HZ / rate as f32,
            ratio: 1.0,
            stretch_ratio: 1.0,
            enabled: false,
            wet: 0.0,
            fade_step: 1.0 / frames_for_ms(FADE_MS, rate).max(1) as f32,
            stretch: None,
            scratch: Vec::with_capacity(SCRATCH_FRAMES * ch),
        }
    }

    pub fn set_ratio(&mut self, ratio: f32) {
        let next = if ratio.is_finite() {
            ratio.clamp(0.25, 4.0)
        } else {
            1.0
        };
        if is_unity(next) {
            self.ratio = 1.0;
            self.enabled = false;
            return;
        }
        let was_bypassed = self.is_bypassed();
        let stretch = self
            .stretch
            .get_or_insert_with(|| Stretch::preset_default(self.channels as u32, self.sample_rate));
        if was_bypassed {
            stretch.reset();
        }
        if (next - self.stretch_ratio).abs() > 1e-5 {
            stretch.set_transpose_factor(next, Some(self.tonality_limit));
            self.stretch_ratio = next;
        }
        self.ratio = next;
        self.enabled = true;
    }

    pub fn is_bypassed(&self) -> bool {
        !self.enabled && self.wet == 0.0
    }

    pub fn reset(&mut self) {
        if let Some(stretch) = self.stretch.as_mut() {
            stretch.reset();
        }
        self.wet = if self.enabled { 1.0 } else { 0.0 };
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if self.is_bypassed() || self.channels == 0 {
            return;
        }
        let frames = samples.len() / self.channels;
        let usable = frames * self.channels;
        if usable == 0 {
            return;
        }
        let Some(stretch) = self.stretch.as_mut() else {
            return;
        };

        let slice = &mut samples[..usable];
        for sample in slice.iter_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }

        let chunk_samples = SCRATCH_FRAMES * self.channels;
        for chunk in slice.chunks_mut(chunk_samples) {
            if !self.enabled && self.wet == 0.0 {
                break;
            }
            self.scratch.resize(chunk.len(), 0.0);
            stretch.process(&*chunk, &mut self.scratch);

            let target = if self.enabled { 1.0 } else { 0.0 };
            if self.wet == 1.0 && target == 1.0 {
                chunk.copy_from_slice(&self.scratch);
                continue;
            }
            for (dry_frame, wet_frame) in chunk
                .chunks_exact_mut(self.channels)
                .zip(self.scratch.chunks_exact(self.channels))
            {
                if target > self.wet {
                    self.wet = (self.wet + self.fade_step).min(1.0);
                } else if target < self.wet {
                    self.wet = (self.wet - self.fade_step).max(0.0);
                    if self.wet < BYPASS_BELOW {
                        self.wet = 0.0;
                    }
                }
                let mix = self.wet;
                for (dry, &wet) in dry_frame.iter_mut().zip(wet_frame.iter()) {
                    *dry += (wet - *dry) * mix;
                }
            }
            if !self.enabled && self.wet == 0.0 {
                stretch.reset();
                break;
            }
        }
    }
}
