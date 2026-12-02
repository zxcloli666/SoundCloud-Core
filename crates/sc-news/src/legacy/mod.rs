use std::collections::HashSet;
use std::fs;
use std::path::Path;

use sc_store::legacy::parse_zustand;
use serde_json::Value;

use crate::NewsDoc;

const LEGACY_FILE: &str = "news.json";

pub(crate) fn import(data_dir: &Path) -> Option<NewsDoc> {
    let path = data_dir.join(LEGACY_FILE);
    let bytes = fs::read(&path).ok()?;
    let doc = match parse_zustand(&bytes) {
        Ok(doc) => doc,
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "[News] ignoring corrupt legacy news.json");
            return None;
        }
    };
    let raw = if doc.version < 1 {
        doc.state
            .get("permanentlyDismissed")
            .and_then(Value::as_array)
            .or_else(|| doc.state.get("dismissed").and_then(Value::as_array))
    } else {
        doc.state.get("dismissed").and_then(Value::as_array)
    };
    let dismissed = clean_ids(raw.map(Vec::as_slice).unwrap_or_default());
    tracing::info!(
        count = dismissed.len(),
        version = doc.version,
        "[News] imported dismissed items from legacy news.json"
    );
    Some(NewsDoc { dismissed })
}

fn clean_ids(values: &[Value]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for value in values {
        if let Some(id) = value.as_str()
            && !id.is_empty()
            && seen.insert(id.to_string())
        {
            out.push(id.to_string());
        }
    }
    out
}
