mod atomic_eq;
mod control;
#[cfg(feature = "diag")]
mod diag;
mod sync;
#[cfg(test)]
mod tests;

use std::sync::atomic::Ordering;
#[cfg(feature = "diag")]
use std::time::Instant;

#[cfg(feature = "analyser")]
use crate::analyser::SpectrumAnalyser;
#[cfg(feature = "eq")]
use crate::eq::EqProcessor;
#[cfg(feature = "fx")]
use crate::fx::EffectsChain;
#[cfg(feature = "limiter")]
use crate::limiter::LookaheadLimiter;
#[cfg(feature = "pitch")]
use crate::pitch::PitchProcessor;
#[cfg(feature = "diag")]
use sc_audio_diag::TraceKind;

pub use control::DspControl;

pub struct DspPipeline {
    pub(super) control: DspControl,
    sample_rate: u32,
    pub(super) channels: usize,
    pub(super) seen_gen: u64,
    pub(super) gain: f32,
    #[cfg(feature = "limiter")]
    pub(super) limiter_enabled: bool,
    pub(super) last_bypassed: bool,
    #[cfg(feature = "eq")]
    pub(super) eq: EqProcessor,
    #[cfg(feature = "fx")]
    pub(super) fx: EffectsChain,
    #[cfg(feature = "pitch")]
    pub(super) pitch: PitchProcessor,
    #[cfg(feature = "limiter")]
    pub(super) limiter: LookaheadLimiter,
    #[cfg(feature = "analyser")]
    pub(super) analyser: SpectrumAnalyser,
}

impl DspPipeline {
    pub fn new(sample_rate: u32, channels: usize, control: DspControl) -> Self {
        let rate = sample_rate.max(1);
        let ch = channels.max(1);
        #[cfg(feature = "eq")]
        let eq_params = control.eq.load();
        #[cfg(feature = "fx")]
        let fx_params = control.fx.clone();

        let mut pipe = Self {
            control,
            sample_rate: rate,
            channels: ch,
            seen_gen: 0,
            gain: 1.0,
            #[cfg(feature = "limiter")]
            limiter_enabled: true,
            last_bypassed: true,
            #[cfg(feature = "eq")]
            eq: EqProcessor::new(rate, ch, eq_params),
            #[cfg(feature = "fx")]
            fx: EffectsChain::new(fx_params, rate),
            #[cfg(feature = "pitch")]
            pitch: PitchProcessor::new(ch, rate),
            #[cfg(feature = "limiter")]
            limiter: LookaheadLimiter::new(ch, rate),
            #[cfg(feature = "analyser")]
            analyser: SpectrumAnalyser::new(rate),
        };
        pipe.sync_params();
        let bypassed = pipe.check_bypassed();
        pipe.last_bypassed = bypassed;
        pipe.control
            .effective_bypassed
            .store(bypassed, Ordering::Release);
        pipe
    }

    pub fn control(&self) -> &DspControl {
        &self.control
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn is_bypassed(&mut self) -> bool {
        self.sync_params();
        self.check_bypassed()
    }

    pub fn reset(&mut self) {
        #[cfg(feature = "eq")]
        self.eq.reset();
        #[cfg(feature = "fx")]
        self.fx.reset();
        #[cfg(feature = "pitch")]
        self.pitch.reset();
        #[cfg(feature = "limiter")]
        self.limiter.reset();
        #[cfg(feature = "analyser")]
        {
            self.analyser.reset();
            self.control.clear_spectrum();
        }
    }

    #[cfg(feature = "analyser")]
    pub fn spectrum_bins(&mut self) -> &[f32] {
        let bins = self.analyser.compute_bins();
        self.control.store_spectrum(bins);
        bins
    }

    pub fn process_interleaved(&mut self, samples: &mut [f32]) {
        if samples.is_empty() || self.channels == 0 {
            return;
        }
        #[cfg(feature = "diag")]
        let started = Instant::now();
        #[cfg(feature = "diag")]
        self.control.pre_tap.write_samples(samples);

        self.sync_params();
        if self.check_bypassed() {
            self.enter_bypass();
            #[cfg(feature = "diag")]
            self.record_diag(samples, started, true, 0.0);
            return;
        }

        if self.last_bypassed {
            self.last_bypassed = false;
            self.control
                .effective_bypassed
                .store(false, Ordering::Release);
            #[cfg(feature = "diag")]
            self.control.trace.push(TraceKind::BypassChanged, 0, 0);
        }

        for sample in samples.iter_mut() {
            if !sample.is_finite() {
                *sample = 0.0;
            }
        }
        if (self.gain - 1.0).abs() > 1e-4 {
            for sample in samples.iter_mut() {
                *sample *= self.gain;
            }
        }
        #[cfg(feature = "pitch")]
        self.pitch.process_interleaved(samples);
        #[cfg(feature = "eq")]
        self.eq.process_interleaved(samples, self.channels);
        #[cfg(feature = "fx")]
        self.fx.process_interleaved(samples, self.channels);
        #[cfg(feature = "limiter")]
        let gr_db = if self.limiter_enabled {
            self.limiter.process_interleaved(samples);
            self.limiter.gain_reduction_db()
        } else {
            0.0
        };
        #[cfg(not(feature = "limiter"))]
        let gr_db = 0.0f32;
        #[cfg(feature = "analyser")]
        {
            self.analyser.push_interleaved(samples, self.channels);
            if let Some(bins) = self.analyser.take_ready_bins() {
                self.control.store_spectrum(bins);
            }
        }

        if self.check_bypassed() {
            self.enter_bypass();
        }
        #[cfg(feature = "diag")]
        {
            self.control.post_tap.write_samples(samples);
            self.record_diag(samples, started, self.last_bypassed, gr_db);
        }
        #[cfg(not(feature = "diag"))]
        let _ = gr_db;
    }
}
