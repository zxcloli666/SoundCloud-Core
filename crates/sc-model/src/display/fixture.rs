use serde_json::{Value, json};

use crate::Track;

pub fn track(title: &str, uploader: &str, enrichment: Option<Value>) -> Track {
    let mut value = json!({
        "id": 1,
        "urn": "soundcloud:tracks:1",
        "title": title,
        "duration": 1000,
        "artwork_url": null,
        "user": {
            "id": 9,
            "urn": "soundcloud:users:9",
            "username": uploader,
            "avatar_url": "a",
        },
    });
    if let Some(enrichment) = enrichment {
        value["enrichment"] = enrichment;
    }
    serde_json::from_value(value).unwrap()
}

pub fn artist(id: &str, name: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "source": "mb",
        "confidence": 0.9,
        "verified": true,
    })
}

pub fn participant(id: &str, name: &str, role: &str) -> Value {
    json!({ "artist": artist(id, name), "role": role, "confidence": 0.8 })
}

pub fn enriched(primary: (&str, &str), participants: Vec<Value>) -> Value {
    json!({
        "state": "done",
        "upload_kind": "original",
        "availability": "indexed",
        "primary_artist": artist(primary.0, primary.1),
        "participants": participants,
    })
}
