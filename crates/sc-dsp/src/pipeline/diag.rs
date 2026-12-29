use std::time::Instant;

#[cfg(feature = "fx")]
use crate::fx::{EffectsChain, STAGE_BASS, STAGE_PAN, STAGE_REVERB};
use sc_audio_diag::StageMask;

use super::DspPipeline;

impl DspPipeline {
    pub(super) fn record_diag(
        &self,
        samples: &[f32],
        started: Instant,
        bypassed: bool,
        gr_db: f32,
    ) {
        let frames = (samples.len() / self.channels) as u64;
        let elapsed_us = started.elapsed().as_micros() as u64;
        let (mut peak_l, mut peak_r, mut clips) = (0.0f32, 0.0f32, 0u64);
        for frame in samples.chunks_exact(self.channels) {
            let l = frame[0].abs();
            peak_l = peak_l.max(l);
            if l > 1.001 {
                clips += 1;
            }
            if self.channels >= 2 {
                let r = frame[1].abs();
                peak_r = peak_r.max(r);
                if r > 1.001 {
                    clips += 1;
                }
            }
        }
        if self.channels == 1 {
            peak_r = peak_l;
        }
        self.control.stats.set_stages(self.stage_mask(), bypassed);
        self.control
            .stats
            .record_callback(frames, elapsed_us, peak_l, peak_r, gr_db, clips);
    }

    fn stage_mask(&self) -> StageMask {
        let mut mask = 0u32;
        if (self.gain - 1.0).abs() > 1e-4 {
            mask |= StageMask::GAIN;
        }
        #[cfg(feature = "pitch")]
        if !self.pitch.is_bypassed() {
            mask |= StageMask::PITCH;
        }
        #[cfg(feature = "eq")]
        if !self.eq.is_bypassed() {
            mask |= StageMask::EQ;
        }
        #[cfg(feature = "fx")]
        if EffectsChain::supports_channels(self.channels) {
            let fx = self.fx.active_mask();
            if fx & STAGE_REVERB != 0 {
                mask |= StageMask::REVERB;
            }
            if fx & STAGE_PAN != 0 {
                mask |= StageMask::PAN_8D;
            }
            if fx & STAGE_BASS != 0 {
                mask |= StageMask::BASS;
            }
        }
        #[cfg(feature = "limiter")]
        if self.limiter_enabled && !self.check_bypassed() {
            mask |= StageMask::LIMITER;
        }
        #[cfg(feature = "analyser")]
        if self.analyser.is_enabled() {
            mask |= StageMask::ANALYSER;
        }
        StageMask(mask)
    }
}
