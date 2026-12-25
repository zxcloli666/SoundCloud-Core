use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

use crate::own::{OwnDoc, OwnInput, Pending};

const FILE: &str = "sc-own-lyrics.json";
const VERSION: u32 = 1;

#[derive(Deserialize)]
struct File {
    #[serde(default)]
    version: u32,
    state: State,
}

#[derive(Deserialize)]
struct State {
    #[serde(default)]
    pending: std::collections::BTreeMap<String, Value>,
}

#[derive(Deserialize)]
struct Old {
    user: String,
    urn: String,
    input: OwnInput,
    at: f64,
}

pub(crate) fn import(data_dir: &Path) -> Option<OwnDoc> {
    let bytes = super::read(data_dir, FILE)?;
    let file: File = match serde_json::from_slice(&bytes) {
        Ok(file) => file,
        Err(error) => {
            tracing::warn!(%error, "[Lyrics] old own lyrics file is unreadable");
            return None;
        }
    };
    if file.version != VERSION {
        tracing::info!(
            version = file.version,
            "[Lyrics] old own lyrics file version is not imported"
        );
        return None;
    }
    let mut old: Vec<Old> = file
        .state
        .pending
        .into_values()
        .filter_map(|value| serde_json::from_value(value).ok())
        .filter(|entry: &Old| {
            entry.input.plain_text.is_some()
                || entry.input.synced_lrc.is_some()
                || entry.input.synced_words.is_some()
        })
        .collect();
    old.sort_by(|a, b| a.at.total_cmp(&b.at));
    let mut doc = OwnDoc::default();
    for entry in old {
        doc.keep(Pending {
            user: entry.user,
            urn: entry.urn,
            input: entry.input,
            at: entry.at.max(0.0) as u64,
        });
    }
    Some(doc)
}
