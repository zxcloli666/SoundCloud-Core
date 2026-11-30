use std::collections::BTreeMap;
use std::path::Path;

use sc_model::Track;
use serde_json::Value;

use super::index::{OfflineCollection, OfflineIndex};

const FILE: &str = "offline-index.json";

pub(crate) fn import(data_dir: &Path) -> Option<OfflineIndex> {
    let bytes = std::fs::read(data_dir.join(FILE)).ok()?;
    let imported = parse(&bytes)?;
    tracing::info!(
        "[Offline] index imported from the old app file: {} liked, {} tracks, {} collections",
        imported.liked_urns.len(),
        imported.tracks_by_urn.len(),
        imported.collections.len()
    );
    Some(imported)
}

pub(crate) fn parse(bytes: &[u8]) -> Option<OfflineIndex> {
    let root: Value = serde_json::from_slice(bytes).ok()?;
    let root = root.as_object()?;
    let mut dropped = 0usize;
    let tracks_by_urn: BTreeMap<String, Track> = entries(root.get("tracksByUrn"))
        .into_iter()
        .filter_map(
            |(urn, value)| match serde_json::from_value::<Track>(value) {
                Ok(track) => Some((urn, track)),
                Err(_) => {
                    dropped += 1;
                    None
                }
            },
        )
        .collect();
    let collections: BTreeMap<String, OfflineCollection> = entries(root.get("collections"))
        .into_iter()
        .filter_map(
            |(scope, value)| match serde_json::from_value::<OfflineCollection>(value) {
                Ok(collection) => Some((scope, collection)),
                Err(_) => {
                    dropped += 1;
                    None
                }
            },
        )
        .collect();
    if dropped > 0 {
        tracing::warn!(
            "[Offline] {dropped} entries of the old index did not parse and were dropped"
        );
    }
    Some(OfflineIndex {
        liked_urns: strings(root.get("likedUrns")),
        tracks_by_urn,
        updated_at: root.get("updatedAt").and_then(Value::as_u64),
        cache_order: strings(root.get("cacheOrder")),
        collections,
        pinned_urns: strings(root.get("pinnedUrns")),
    })
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

fn entries(value: Option<&Value>) -> Vec<(String, Value)> {
    value
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect()
}
