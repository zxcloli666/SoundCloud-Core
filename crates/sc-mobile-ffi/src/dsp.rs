use std::sync::{Arc, Mutex, PoisonError};

#[cfg(feature = "diag")]
use sc_audio_diag::CodecKind;
#[cfg(any(feature = "dsp-eq", feature = "sound"))]
use sc_dsp::EqParams;
#[cfg(any(feature = "dsp-fx", feature = "sound"))]
use sc_dsp::FxSettings;
use sc_dsp::{DspControl, DspPipeline, EQ_BANDS};

use crate::diag;
use crate::error::MobileError;
use crate::pcm_abi::{register_pipeline, unregister_pipeline};

#[derive(uniffi::Object)]
pub struct MobileDsp {
    handle: u64,
    control: DspControl,
    pipeline: Arc<Mutex<DspPipeline>>,
    sample_rate: u32,
    channels: u16,
}

impl Drop for MobileDsp {
    fn drop(&mut self) {
        unregister_pipeline(self.handle);
    }
}

impl MobileDsp {
    #[cfg(feature = "sound")]
    pub(crate) fn apply_sound_params(&self, eq: EqParams, fx: FxSettings, premium: bool) {
        self.control.set_eq(eq);
        #[cfg(feature = "dsp-fx")]
        {
            self.control.set_premium(premium);
            self.control.set_fx(fx);
        }
        #[cfg(not(feature = "dsp-fx"))]
        let _ = (fx, premium);
    }

    #[cfg(test)]
    pub(crate) fn pipeline(&self) -> &Arc<Mutex<DspPipeline>> {
        &self.pipeline
    }
}

#[uniffi::export]
impl MobileDsp {
    #[uniffi::constructor]
    pub fn new(sample_rate: u32, channels: u16) -> Result<Self, MobileError> {
        if sample_rate == 0 {
            return Err(MobileError::InvalidArg {
                reason: "sample_rate must be positive".into(),
            });
        }
        if channels == 0 || channels > 8 {
            return Err(MobileError::InvalidArg {
                reason: "channels must be in 1..=8".into(),
            });
        }
        let control = DspControl::new();
        #[cfg(feature = "diag")]
        {
            let stats = control.stats();
            stats.set_source_format(CodecKind::Pcm, sample_rate, channels);
            stats.set_output_format(sample_rate, channels, 0);
        }
        let pipeline = Arc::new(Mutex::new(DspPipeline::new(
            sample_rate,
            usize::from(channels),
            control.clone(),
        )));
        let handle = register_pipeline(Arc::clone(&pipeline), control.clone());
        tracing::info!(
            target: "sc_mobile_ffi::dsp",
            handle,
            sample_rate,
            channels,
            "mobile dsp initialized"
        );
        Ok(Self {
            handle,
            control,
            pipeline,
            sample_rate,
            channels,
        })
    }

    pub fn raw_handle(&self) -> u64 {
        self.handle
    }

    pub fn is_bypassed(&self) -> bool {
        self.control.is_effectively_bypassed()
    }

    pub fn set_gain(&self, gain: f32) {
        self.control.set_gain(gain);
    }

    pub fn set_eq(
        &self,
        enabled: bool,
        gains: Vec<f64>,
        preamp: Option<f64>,
    ) -> Result<(), MobileError> {
        if gains.len() != EQ_BANDS {
            return Err(MobileError::InvalidArg {
                reason: format!("expected {EQ_BANDS} EQ bands, got {}", gains.len()),
            });
        }
        #[cfg(feature = "dsp-eq")]
        {
            let clamped = sc_dsp::eq::band_gains(&gains);
            let resolved = sc_dsp::eq::resolve_preamp(&clamped, preamp);
            self.control.set_eq(EqParams {
                enabled,
                gains: clamped,
                preamp: resolved,
            });
            Ok(())
        }
        #[cfg(not(feature = "dsp-eq"))]
        {
            let _ = (enabled, preamp);
            Err(MobileError::FeatureDisabled {
                feature: "dsp-eq".into(),
            })
        }
    }

    pub fn set_fx(
        &self,
        reverb: f32,
        room: f32,
        warmth: f32,
        eight_d: bool,
        eight_d_hz: f32,
        bass_db: f32,
    ) -> Result<(), MobileError> {
        #[cfg(feature = "dsp-fx")]
        {
            self.control.set_fx(FxSettings {
                reverb,
                room,
                warmth,
                eight_d,
                eight_d_hz,
                bass_db,
            });
            Ok(())
        }
        #[cfg(not(feature = "dsp-fx"))]
        {
            let _ = (reverb, room, warmth, eight_d, eight_d_hz, bass_db);
            Err(MobileError::FeatureDisabled {
                feature: "dsp-fx".into(),
            })
        }
    }

    pub fn set_premium(&self, premium: bool) {
        #[cfg(feature = "dsp-fx")]
        self.control.set_premium(premium);
        #[cfg(not(feature = "dsp-fx"))]
        let _ = premium;
    }

    pub fn set_pitch_ratio(&self, ratio: f32) {
        self.control.set_pitch_ratio(ratio);
    }

    pub fn set_limiter_enabled(&self, enabled: bool) {
        self.control.set_limiter_enabled(enabled);
    }

    pub fn set_analyser_enabled(&self, enabled: bool) {
        self.control.set_analyser_enabled(enabled);
    }

    pub fn spectrum_bins(&self) -> Vec<f32> {
        #[cfg(feature = "dsp-analyser")]
        {
            self.control.spectrum_bins().to_vec()
        }
        #[cfg(not(feature = "dsp-analyser"))]
        {
            Vec::new()
        }
    }

    pub fn process_interleaved(&self, mut samples: Vec<f32>) -> Vec<f32> {
        let mut pipe = self.pipeline.lock().unwrap_or_else(PoisonError::into_inner);
        pipe.process_interleaved(&mut samples);
        samples
    }

    pub fn reset(&self) {
        let mut pipe = self.pipeline.lock().unwrap_or_else(PoisonError::into_inner);
        pipe.reset();
    }

    pub fn debug_snapshot_json(&self) -> Result<String, MobileError> {
        diag::snapshot_json(&self.control)
    }

    pub fn dump_trace_json(&self) -> Result<String, MobileError> {
        diag::trace_json(&self.control)
    }

    pub fn start_pre_wav_tap(&self, path: String, max_secs: f32) -> Result<(), MobileError> {
        diag::start_pre_tap(
            &self.control,
            path,
            self.sample_rate,
            self.channels,
            max_secs,
        )
    }

    pub fn start_post_wav_tap(&self, path: String, max_secs: f32) -> Result<(), MobileError> {
        diag::start_post_tap(
            &self.control,
            path,
            self.sample_rate,
            self.channels,
            max_secs,
        )
    }

    pub fn stop_wav_taps(&self) -> Result<(), MobileError> {
        diag::stop_taps(&self.control)
    }
}
