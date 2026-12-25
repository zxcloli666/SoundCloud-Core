use std::sync::{Arc, Mutex, PoisonError};

use sc_audio_fp::CaptureAccumulator;

use crate::types::{RecognizeLevel, RecognizeProbe};

#[derive(uniffi::Object)]
pub struct RecognizeSession {
    acc: Mutex<CaptureAccumulator>,
}

#[uniffi::export]
impl RecognizeSession {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            acc: Mutex::new(CaptureAccumulator::new()),
        })
    }

    #[uniffi::constructor]
    pub fn with_max_seconds(max_seconds: u32) -> Arc<Self> {
        Arc::new(Self {
            acc: Mutex::new(CaptureAccumulator::with_max_seconds(max_seconds)),
        })
    }

    pub fn push_pcm_i16(
        &self,
        samples: Vec<i16>,
        sample_rate: u32,
        channels: u16,
    ) -> RecognizeLevel {
        let mut acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        acc.push_i16(&samples, sample_rate, channels).into()
    }

    pub fn push_pcm_f32(
        &self,
        samples: Vec<f32>,
        sample_rate: u32,
        channels: u16,
    ) -> RecognizeLevel {
        let mut acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        acc.push_f32(&samples, sample_rate, channels).into()
    }

    pub fn level(&self) -> RecognizeLevel {
        let acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        acc.level().into()
    }

    pub fn take_probe(&self, attempt: u8) -> RecognizeProbe {
        let acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        let probe = acc.build_probe();
        RecognizeProbe {
            attempt,
            duration_ms: probe.duration_ms,
            shazam_uri: probe.shazam_uri,
            local_fp: probe.local_fp,
        }
    }

    pub fn elapsed_ms(&self) -> u32 {
        let acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        acc.elapsed_ms()
    }

    pub fn reset(&self) {
        let mut acc = self.acc.lock().unwrap_or_else(PoisonError::into_inner);
        acc.reset();
    }
}
