use std::fs;
use std::path::Path;

use sc_store::legacy::parse_zustand;
use serde_json::Value;

use crate::store::{DISCORD_NEWS_ID, NewsDoc, clean_ids, push_unique};

const LEGACY_FILE: &str = "news.json";

pub(crate) fn import(data_dir: &Path) -> Option<NewsDoc> {
    let path = data_dir.join(LEGACY_FILE);
    let bytes = fs::read(&path).ok()?;
    let doc = match parse_zustand(&bytes) {
        Ok(doc) => doc,
        Err(error) => {
            tracing::warn!(
                path = %path.display(),
                %error,
                "[News] ignoring corrupt legacy news.json"
            );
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
    let mut ids = clean_ids(raw.map(Vec::as_slice).unwrap_or_default());
    push_unique(&mut ids, DISCORD_NEWS_ID);
    tracing::info!(
        count = ids.len(),
        version = doc.version,
        "[News] imported dismissed items from legacy news.json"
    );
    Some(NewsDoc {
        dismissed: ids.clone(),
        banner_dismissed: Vec::new(),
        seen_announcements: ids.clone(),
        read_ids: ids,
        installed_at: None,
        checked_at: None,
    })
}
