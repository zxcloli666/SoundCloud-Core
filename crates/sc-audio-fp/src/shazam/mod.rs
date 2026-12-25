mod peaks;
mod wire;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;

use crate::resample::TARGET_SAMPLE_RATE;

pub use peaks::ShazamGenerator;
pub use wire::{
    SHAZAM_URI_PREFIX, ShazamError, decode_shazam_binary, decode_shazam_uri, encode_shazam_binary,
    encode_shazam_uri,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u32)]
pub enum FrequencyBand {
    Band250_520 = 0,
    Band520_1450 = 1,
    Band1450_3500 = 2,
    Band3500_5500 = 3,
}

impl FrequencyBand {
    pub fn from_hz(hz: f32) -> Option<Self> {
        if (250.0..520.0).contains(&hz) {
            Some(Self::Band250_520)
        } else if (520.0..1450.0).contains(&hz) {
            Some(Self::Band520_1450)
        } else if (1450.0..3500.0).contains(&hz) {
            Some(Self::Band1450_3500)
        } else if (3500.0..=5500.0).contains(&hz) {
            Some(Self::Band3500_5500)
        } else {
            None
        }
    }

    pub fn from_id(id: u32) -> Option<Self> {
        match id {
            0 => Some(Self::Band250_520),
            1 => Some(Self::Band520_1450),
            2 => Some(Self::Band1450_3500),
            3 => Some(Self::Band3500_5500),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FrequencyPeak {
    pub fft_pass_number: u32,
    pub peak_magnitude: u16,
    pub corrected_peak_frequency_bin: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShazamSignature {
    pub sample_rate_hz: u32,
    pub number_samples: u32,
    pub bands: BTreeMap<FrequencyBand, Vec<FrequencyPeak>>,
}

impl ShazamSignature {
    pub fn empty_16k() -> Self {
        Self {
            sample_rate_hz: TARGET_SAMPLE_RATE,
            number_samples: 0,
            bands: BTreeMap::new(),
        }
    }

    pub fn sample_ms(&self) -> u32 {
        if self.sample_rate_hz == 0 {
            return 0;
        }
        ((self.number_samples as u64 * 1000) / self.sample_rate_hz as u64).min(u32::MAX as u64)
            as u32
    }

    pub fn total_peaks(&self) -> usize {
        self.bands.values().map(Vec::len).sum()
    }

    pub fn to_binary(&self) -> Vec<u8> {
        encode_shazam_binary(self)
    }

    pub fn to_uri(&self) -> String {
        encode_shazam_uri(self)
    }
}
