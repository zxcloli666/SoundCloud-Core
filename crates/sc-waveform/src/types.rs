use serde::{Deserialize, Serialize};
use ts_rs::TS;

pub const METHOD_BARS: &str = "waveform.bars";
pub const MAX_BARS: usize = 512;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct WaveformBars {
    pub bars: Vec<f64>,
}

#[derive(Debug, Clone, Default, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
#[ts(optional_fields = nullable)]
pub struct WaveformBarsArgs {
    pub urn: Option<String>,
    pub url: Option<String>,
    pub count: u32,
    pub start_ms: Option<u32>,
    pub length_ms: Option<u32>,
    pub duration_ms: Option<u32>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RawWaveform {
    pub height: f32,
    pub samples: Vec<f32>,
}
