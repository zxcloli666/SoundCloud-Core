use sc_audio::eq::{self, EqFormat};
use sc_rpc::RpcError;
use sc_settings::EQ_BAND_COUNT;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::sound::Sound;

pub const NO_FILTERS: &str = "no_filters";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum EqFileFormat {
    Apo,
    Graphic,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct EqImported {
    pub gains: [f64; EQ_BAND_COUNT],
    pub preamp: Option<f64>,
    pub used: usize,
    pub skipped: Vec<String>,
    pub deviation: f64,
}

impl Sound {
    pub fn import_eq(&self, text: &str) -> Result<EqImported, RpcError> {
        let found =
            eq::import(text).map_err(|error| RpcError::new(NO_FILTERS, error.to_string()))?;
        self.edit_eq(|current, _| Ok(current.imported(found.gains, found.preamp)))?;
        Ok(EqImported {
            gains: found.gains,
            preamp: found.preamp,
            used: found.used,
            skipped: found.skipped,
            deviation: found.deviation,
        })
    }

    pub fn export_eq(&self, format: EqFileFormat) -> String {
        let current = self.eq();
        let format = match format {
            EqFileFormat::Apo => EqFormat::Apo,
            EqFileFormat::Graphic => EqFormat::Graphic,
        };
        eq::export(&current.gains, current.preamp, format)
    }
}
