use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use sc_store::{Doc, Error, Migrations, Store};
use serde::{Deserialize, Serialize};

const DOC_NAME: &str = "phone_link";
const DOC_VERSION: u32 = 1;
const LEGACY_FILE: &str = "sc-mobile-link.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Stored {
    pub flow: Option<Flow>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Flow {
    pub id: String,
    pub started_at: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
struct LegacyFlow {
    id: String,
    #[serde(alias = "startedAt")]
    started_at: u64,
}

pub(crate) fn open(store: &Store, data_dir: &Path) -> Result<Doc<Stored>, Error> {
    let existed = store.root().join(format!("{DOC_NAME}.json")).exists();
    let doc = store.doc_with::<Stored>(DOC_NAME, Migrations::new(DOC_VERSION))?;
    if !existed && let Some(flow) = import_legacy(data_dir) {
        tracing::info!("[Link] phone link imported from the old app files");
        doc.set(Stored { flow: Some(flow) });
    }
    Ok(doc)
}

fn import_legacy(data_dir: &Path) -> Option<Flow> {
    let path = data_dir.join(LEGACY_FILE);
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == ErrorKind::NotFound => return None,
        Err(err) => {
            tracing::warn!(path = %path.display(), %err, "[Link] failed to read legacy phone link");
            return None;
        }
    };
    let legacy: LegacyFlow = match serde_json::from_slice(&bytes) {
        Ok(legacy) => legacy,
        Err(err) => {
            tracing::warn!(%err, "[Link] failed to parse legacy phone link");
            return None;
        }
    };
    if legacy.id.trim().is_empty() {
        return None;
    }
    Some(Flow {
        id: legacy.id,
        started_at: legacy.started_at,
    })
}
