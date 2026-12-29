use sc_dsp::eq::{self, EqFormat};
use serde::{Deserialize, Serialize};

use crate::presets::EQ_BAND_COUNT;

pub const NO_FILTERS: &str = "no_filters";
pub const EQ_OPEN_EXTENSIONS: [&str; 2] = ["txt", "peace"];
pub const EQ_SAVE_EXTENSIONS: [&str; 1] = ["txt"];
pub const EQ_FILE_MAX: u64 = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum EqFileFormat {
    Apo,
    Graphic,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[cfg_attr(feature = "ts-types", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub struct EqImported {
    pub gains: [f64; EQ_BAND_COUNT],
    pub preamp: Option<f64>,
    pub used: usize,
    pub skipped: Vec<String>,
    pub deviation: f64,
}

pub fn auto_preamp(gains: &[f64]) -> f64 {
    eq::auto_preamp(gains)
}

pub fn decode_eq_bytes(bytes: &[u8]) -> String {
    eq::decode(bytes)
}

pub fn import_eq_text(text: &str) -> Result<EqImported, String> {
    let found = eq::import(text)?;
    Ok(EqImported {
        gains: found.gains,
        preamp: found.preamp,
        used: found.used,
        skipped: found.skipped,
        deviation: found.deviation,
    })
}

pub fn export_eq_text(gains: &[f64], preamp: Option<f64>, format: EqFileFormat) -> String {
    let format = match format {
        EqFileFormat::Apo => EqFormat::Apo,
        EqFileFormat::Graphic => EqFormat::Graphic,
    };
    eq::export(gains, preamp, format)
}
