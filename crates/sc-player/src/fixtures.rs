use std::sync::Arc;

use sc_model::Track;
use serde_json::json;

use crate::queue::{Queue, Tracks};

pub(crate) fn track(id: i64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": 180000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub(crate) fn list(ids: impl IntoIterator<Item = i64>) -> Tracks {
    ids.into_iter().map(|id| Arc::new(track(id))).collect()
}

pub(crate) fn ids(tracks: &[Arc<Track>]) -> Vec<i64> {
    tracks.iter().map(|track| track.id).collect()
}

pub(crate) fn queue_of(ids: impl IntoIterator<Item = i64>, index: usize) -> Queue {
    Queue {
        tracks: list(ids),
        index: Some(index),
        ..Queue::default()
    }
}

pub(crate) fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}
