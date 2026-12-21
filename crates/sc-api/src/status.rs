use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

const DOC_NAME: &str = "app_status";
const DOC_VERSION: u32 = 1;
const LEGACY_FILE: &str = "sc-app-status.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct AppStatus {
    #[serde(alias = "offlineBypass")]
    pub offline_bypass: bool,
}

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase", default)]
struct LegacyStatus {
    offline_bypass: bool,
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<AppStatus>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<AppStatus>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(status) = import_legacy(data_dir) {
        tracing::info!(
            offline_bypass = status.offline_bypass,
            "[Api] app status imported from the old app files"
        );
        doc.set(status);
    }
    Ok(doc)
}

fn import_legacy(data_dir: &Path) -> Option<AppStatus> {
    let path = data_dir.join(LEGACY_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!(path = %path.display(), %err, "[Api] failed to read legacy app status");
            return None;
        }
    };
    let doc = match sc_store::legacy::parse_zustand(&bytes) {
        Ok(doc) => doc,
        Err(err) => {
            tracing::warn!(%err, "[Api] failed to parse legacy app status");
            return None;
        }
    };
    let legacy: LegacyStatus = match serde_json::from_value(doc.state) {
        Ok(legacy) => legacy,
        Err(err) => {
            tracing::warn!(%err, "[Api] failed to decode legacy app status");
            return None;
        }
    };
    Some(AppStatus {
        offline_bypass: legacy.offline_bypass,
    })
}
