use sc_rpc::RpcError;
use sc_sound::{EqFileFormat, EqImported, NO_FILTERS, export_eq_text, import_eq_text};

use crate::sound::Sound;

impl Sound {
    pub fn import_eq(&self, text: &str) -> Result<EqImported, RpcError> {
        let found = import_eq_text(text).map_err(|error| RpcError::new(NO_FILTERS, error))?;
        self.edit_eq(|current, _| Ok(current.imported(found.gains, found.preamp)))?;
        Ok(found)
    }

    pub fn export_eq(&self, format: EqFileFormat) -> String {
        let current = self.eq();
        export_eq_text(&current.gains, current.preamp, format)
    }
}
