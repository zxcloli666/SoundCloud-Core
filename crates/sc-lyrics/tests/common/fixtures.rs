use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use sc_api::testing::{Hit, Reply};
use sc_model::Track;
use serde_json::{Value, json};

pub const ME: &str = "soundcloud:users:7";
pub const ME_JSON: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;
pub const SONG: &str = "[00:10.00]first\n[00:20.00]second\n[00:30.00]third";

#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<HashMap<String, VecDeque<Reply>>>>);

impl Script {
    pub fn on(self, key: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), replies.into_iter().collect());
        self
    }

    pub fn put(&self, key: &str, replies: impl IntoIterator<Item = Reply>) {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), replies.into_iter().collect());
    }

    pub(super) fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let keys = [
            format!("{} {}", hit.method, hit.path),
            format!("{} {path}", hit.method),
            hit.path.clone(),
            path.to_string(),
        ];
        let mut rules = self.0.lock().unwrap();
        let Some(key) = keys.iter().find(|key| rules.contains_key(*key)) else {
            return Reply::json(200, "{}");
        };
        let queue = rules.get_mut(key).unwrap();
        if queue.len() > 1 {
            return queue.pop_front().unwrap();
        }
        queue
            .front()
            .cloned()
            .unwrap_or_else(|| Reply::json(200, "{}"))
    }
}

pub fn write_old(root: &Path, file: &str, version: u32, state: Value) {
    let dir = root.join("data");
    fs::create_dir_all(&dir).unwrap();
    let body = json!({ "state": state, "version": version });
    fs::write(dir.join(file), body.to_string()).unwrap();
}

pub fn ok(body: &str) -> Reply {
    Reply::json(200, body)
}

pub fn status(code: u16) -> Reply {
    Reply::json(code, &json!({ "code": "failed" }).to_string())
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

pub fn encoded(urn: &str) -> String {
    urn.replace(':', "%3A")
}

pub fn lyrics_path(id: i64) -> String {
    format!("/lyrics/{}", encoded(&urn(id)))
}

pub fn own_path(id: i64) -> String {
    format!("{}/own", lyrics_path(id))
}

pub fn found(lrc: &str) -> Reply {
    ok(&json!({
        "scTrackId": "x",
        "syncedLrc": lrc,
        "plainText": null,
        "source": "lrclib",
        "language": "en",
        "languageConfidence": 0.9,
        "status": "found",
    })
    .to_string())
}

pub fn plain(text: &str) -> Reply {
    ok(
        &json!({ "plainText": text, "syncedLrc": null, "source": "genius", "status": "found" })
            .to_string(),
    )
}

pub fn pending() -> Reply {
    ok(
        &json!({ "plainText": null, "syncedLrc": null, "source": "none", "status": "pending" })
            .to_string(),
    )
}

pub fn saved(lrc: &str) -> Reply {
    ok(&json!({
        "syncedLrc": lrc,
        "plainText": null,
        "source": "user",
        "status": "found",
        "own": true,
    })
    .to_string())
}

pub fn track(id: i64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": 180000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub fn comment(id: i64, stamp: Option<u32>, body: &str) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:comments:{id}"),
        "body": body,
        "created_at": "2026-11-30T10:00:00Z",
        "timestamp": stamp,
        "track_id": 1,
        "user": { "id": 9, "urn": "soundcloud:users:9", "username": "fan" },
    })
}

pub fn comments_page(items: Vec<Value>) -> Reply {
    ok(&json!({ "collection": items, "has_more": false }).to_string())
}
