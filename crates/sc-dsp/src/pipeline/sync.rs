use std::sync::atomic::Ordering;

#[cfg(feature = "fx")]
use crate::fx::EffectsChain;
#[cfg(feature = "diag")]
use sc_audio_diag::TraceKind;

use super::DspPipeline;

impl DspPipeline {
    pub(super) fn enter_bypass(&mut self) {
        if !self.last_bypassed {
            #[cfg(feature = "limiter")]
            self.limiter.reset();
            self.last_bypassed = true;
            #[cfg(feature = "diag")]
            self.control.trace.push(TraceKind::BypassChanged, 1, 0);
        }
        if !self.control.effective_bypassed.load(Ordering::Relaxed) {
            self.control
                .effective_bypassed
                .store(true, Ordering::SeqCst);
            if self.control.generation.load(Ordering::SeqCst) != self.seen_gen
                && !self.control.is_bypassed()
            {
                self.control
                    .effective_bypassed
                    .store(false, Ordering::Release);
            }
        }
    }

    pub(super) fn sync_params(&mut self) {
        let current = self.control.generation.load(Ordering::Acquire);
        if current == self.seen_gen {
            return;
        }
        #[cfg(feature = "eq")]
        let Some(eq) = self.control.eq.try_load() else {
            return;
        };
        self.seen_gen = current;
        self.gain = f32::from_bits(self.control.gain_bits.load(Ordering::Relaxed));
        #[cfg(feature = "limiter")]
        {
            self.limiter_enabled = self.control.limiter_enabled.load(Ordering::Relaxed);
        }
        #[cfg(feature = "pitch")]
        self.pitch.set_ratio(f32::from_bits(
            self.control.pitch_bits.load(Ordering::Relaxed),
        ));
        #[cfg(feature = "eq")]
        self.eq.set_params(eq);
        #[cfg(feature = "analyser")]
        {
            let on = self.control.analyser_enabled.load(Ordering::Relaxed);
            self.analyser.set_enabled(on);
            if !on {
                self.control.clear_spectrum();
            }
        }
    }

    pub(super) fn check_bypassed(&self) -> bool {
        if (self.gain - 1.0).abs() > 1e-4 {
            return false;
        }
        #[cfg(feature = "eq")]
        if !self.eq.is_bypassed() {
            return false;
        }
        #[cfg(feature = "fx")]
        if EffectsChain::supports_channels(self.channels) && !self.fx.is_bypassed() {
            return false;
        }
        #[cfg(feature = "pitch")]
        if !self.pitch.is_bypassed() {
            return false;
        }
        #[cfg(feature = "analyser")]
        if self.analyser.is_enabled() {
            return false;
        }
        true
    }
}
