use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

#[cfg(feature = "analyser")]
use crate::analyser::NUM_BINS;
#[cfg(feature = "fx")]
use crate::fx::{EffectsParams, Settings as FxSettings};
use crate::types::EqParams;
#[cfg(feature = "diag")]
use sc_audio_diag::{AudioStats, AudioTraceRing, TraceKind, WavTap};

use super::atomic_eq::AtomicEq;

#[derive(Clone)]
pub struct DspControl {
    pub(super) generation: Arc<AtomicU64>,
    pub(super) effective_bypassed: Arc<AtomicBool>,
    pub(super) gain_bits: Arc<AtomicU32>,
    pub(super) pitch_bits: Arc<AtomicU32>,
    pub(super) analyser_enabled: Arc<AtomicBool>,
    pub(super) limiter_enabled: Arc<AtomicBool>,
    pub(super) eq: Arc<AtomicEq>,
    #[cfg(feature = "fx")]
    pub(super) fx: Arc<EffectsParams>,
    #[cfg(feature = "analyser")]
    latest_spectrum: Arc<[AtomicU32; NUM_BINS]>,
    #[cfg(feature = "diag")]
    pub(super) stats: Arc<AudioStats>,
    #[cfg(feature = "diag")]
    pub(super) trace: Arc<AudioTraceRing>,
    #[cfg(feature = "diag")]
    pub(super) pre_tap: Arc<WavTap>,
    #[cfg(feature = "diag")]
    pub(super) post_tap: Arc<WavTap>,
}

impl Default for DspControl {
    fn default() -> Self {
        Self::new()
    }
}

impl DspControl {
    pub fn new() -> Self {
        Self {
            generation: Arc::new(AtomicU64::new(1)),
            effective_bypassed: Arc::new(AtomicBool::new(true)),
            gain_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            pitch_bits: Arc::new(AtomicU32::new(1.0f32.to_bits())),
            analyser_enabled: Arc::new(AtomicBool::new(false)),
            limiter_enabled: Arc::new(AtomicBool::new(true)),
            eq: Arc::new(AtomicEq::new()),
            #[cfg(feature = "fx")]
            fx: Arc::new(EffectsParams::new()),
            #[cfg(feature = "analyser")]
            latest_spectrum: Arc::new(std::array::from_fn(|_| AtomicU32::new(0))),
            #[cfg(feature = "diag")]
            stats: Arc::new(AudioStats::new()),
            #[cfg(feature = "diag")]
            trace: Arc::new(AudioTraceRing::default()),
            #[cfg(feature = "diag")]
            pre_tap: Arc::new(WavTap::new()),
            #[cfg(feature = "diag")]
            post_tap: Arc::new(WavTap::new()),
        }
    }

    pub fn set_gain(&self, gain: f32) {
        let clamped = if gain.is_finite() {
            gain.clamp(0.0, 4.0)
        } else {
            1.0
        };
        self.gain_bits.store(clamped.to_bits(), Ordering::Relaxed);
        self.bump();
    }

    pub fn set_pitch_ratio(&self, ratio: f32) {
        let clamped = if ratio.is_finite() {
            ratio.clamp(0.25, 4.0)
        } else {
            1.0
        };
        self.pitch_bits.store(clamped.to_bits(), Ordering::Relaxed);
        self.bump();
        #[cfg(feature = "diag")]
        self.trace
            .push(TraceKind::PitchUpdated, (clamped * 1000.0) as u64, 0);
    }

    pub fn set_eq(&self, params: EqParams) {
        self.eq.store(params);
        self.bump();
        #[cfg(feature = "diag")]
        self.trace
            .push(TraceKind::EqUpdated, u64::from(params.enabled), 0);
    }

    #[cfg(feature = "fx")]
    pub fn set_fx(&self, settings: FxSettings) {
        self.fx.set(settings);
        self.bump();
        #[cfg(feature = "diag")]
        self.trace.push(
            TraceKind::FxUpdated,
            (settings.reverb * 100.0) as u64,
            u64::from(settings.eight_d),
        );
    }

    #[cfg(feature = "fx")]
    pub fn set_premium(&self, premium: bool) {
        self.fx.set_premium(premium);
        self.bump();
    }

    pub fn set_analyser_enabled(&self, enabled: bool) {
        self.analyser_enabled.store(enabled, Ordering::Relaxed);
        #[cfg(feature = "analyser")]
        if !enabled {
            self.clear_spectrum();
        }
        self.bump();
    }

    pub fn set_limiter_enabled(&self, enabled: bool) {
        self.limiter_enabled.store(enabled, Ordering::Relaxed);
        self.bump();
    }

    pub fn is_bypassed(&self) -> bool {
        let gain = f32::from_bits(self.gain_bits.load(Ordering::Relaxed));
        if (gain - 1.0).abs() > 1e-4 {
            return false;
        }
        #[cfg(feature = "pitch")]
        if (f32::from_bits(self.pitch_bits.load(Ordering::Relaxed)) - 1.0).abs() > 1e-3 {
            return false;
        }
        #[cfg(feature = "analyser")]
        if self.analyser_enabled.load(Ordering::Relaxed) {
            return false;
        }
        #[cfg(feature = "eq")]
        if self.eq.is_enabled() {
            return false;
        }
        #[cfg(feature = "fx")]
        if !self.fx.targets().is_idle() {
            return false;
        }
        true
    }

    pub fn is_effectively_bypassed(&self) -> bool {
        self.effective_bypassed.load(Ordering::Acquire)
    }

    #[cfg(feature = "analyser")]
    pub fn spectrum_bins(&self) -> [f32; NUM_BINS] {
        std::array::from_fn(|i| f32::from_bits(self.latest_spectrum[i].load(Ordering::Relaxed)))
    }

    #[cfg(feature = "analyser")]
    pub(super) fn store_spectrum(&self, bins: &[f32]) {
        for (slot, &val) in self.latest_spectrum.iter().zip(bins.iter()) {
            slot.store(val.to_bits(), Ordering::Relaxed);
        }
    }

    #[cfg(feature = "analyser")]
    pub(super) fn clear_spectrum(&self) {
        for slot in self.latest_spectrum.iter() {
            slot.store(0, Ordering::Relaxed);
        }
    }

    #[cfg(feature = "diag")]
    pub fn stats(&self) -> Arc<AudioStats> {
        self.stats.clone()
    }

    #[cfg(feature = "diag")]
    pub fn trace(&self) -> Arc<AudioTraceRing> {
        self.trace.clone()
    }

    #[cfg(feature = "diag")]
    pub fn pre_tap(&self) -> Arc<WavTap> {
        self.pre_tap.clone()
    }

    #[cfg(feature = "diag")]
    pub fn post_tap(&self) -> Arc<WavTap> {
        self.post_tap.clone()
    }

    fn bump(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
        if !self.is_bypassed() {
            self.effective_bypassed.store(false, Ordering::SeqCst);
        }
    }
}
