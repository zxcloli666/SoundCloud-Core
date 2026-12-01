use std::time::Duration;

use sc_api::testing::{Hit, Reply};
use sc_app::{App, Change};
use serde_json::{Value, json};
use tokio::time::timeout;

pub fn slice(app: &App, key: &str) -> Value {
    app.store()
        .get(key)
        .map(|msg| (*msg.value).clone())
        .unwrap_or(Value::Null)
}

pub async fn wait_slice(app: &App, key: &str, pred: impl Fn(&Value) -> bool) -> Value {
    let mut rx = app.store().bus().subscribe();
    let current = slice(app, key);
    if pred(&current) {
        return current;
    }
    timeout(Duration::from_secs(10), async {
        loop {
            match rx.recv().await {
                Ok(Change::Slice(msg)) if &*msg.key == key && pred(&msg.value) => {
                    return (*msg.value).clone();
                }
                Ok(_) => {}
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    let now = slice(app, key);
                    if pred(&now) {
                        return now;
                    }
                }
                Err(_) => panic!("bus closed while waiting for {key}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timeout waiting for slice {key}: {}", slice(app, key)))
}

pub fn track_json(id: u64, title: &str, artist: &str) -> Value {
    json!({
        "urn": format!("soundcloud:tracks:{id}"),
        "id": id,
        "title": title,
        "duration": 180_000,
        "user": {
            "id": id,
            "urn": format!("soundcloud:users:{id}"),
            "username": artist,
        }
    })
}

pub fn me_reply(premium: bool) -> Reply {
    Reply::json(
        200,
        &json!({
            "urn": "soundcloud:users:999",
            "id": 999,
            "username": "Tester",
            "subscription": { "active": premium }
        })
        .to_string(),
    )
}

pub fn subscription_reply(premium: bool) -> Reply {
    Reply::json(200, &json!({ "premium": premium }).to_string())
}

pub fn user_of(hit: &Hit) -> u64 {
    match hit.header("x-session-id") {
        Some("session-b") => 222,
        _ => 999,
    }
}

pub fn base_reply(hit: &Hit, premium: bool) -> Reply {
    let path = hit.path.split('?').next().unwrap_or("");
    match (hit.method.as_str(), path) {
        ("GET", "/me") => {
            let id = user_of(hit);
            Reply::json(
                200,
                &json!({
                    "urn": format!("soundcloud:users:{id}"),
                    "id": id,
                    "username": format!("User{id}"),
                    "subscription": { "active": premium }
                })
                .to_string(),
            )
        }
        ("GET", "/me/subscription") => subscription_reply(premium),
        ("POST", "/tracks/match") => {
            let body: Value = serde_json::from_str(&hit.body).unwrap();
            let results: Vec<Value> = body["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    let title = item["title"].as_str().unwrap_or("");
                    let digits: String = title.chars().filter(char::is_ascii_digit).collect();
                    if title.starts_with("Miss") {
                        json!({ "urn": null })
                    } else {
                        json!({ "urn": format!("soundcloud:tracks:{}", digits.parse::<u64>().unwrap_or(1)) })
                    }
                })
                .collect();
            Reply::json(200, &json!({ "results": results }).to_string())
        }
        ("GET", "/tracks") => {
            let query = hit.path.split_once('?').map_or("", |(_, query)| query);
            let ids = url::form_urlencoded::parse(query.as_bytes())
                .find(|(key, _)| key == "ids")
                .map(|(_, value)| value.into_owned())
                .unwrap_or_default();
            let collection: Vec<Value> = ids
                .split(',')
                .filter_map(|urn| urn.rsplit(':').next()?.parse::<u64>().ok())
                .map(|id| track_json(id, &format!("Track {id}"), "Artist"))
                .collect();
            Reply::json(200, &json!({ "collection": collection }).to_string())
        }
        ("GET", "/me/playlists") => Reply::json(200, r#"{"collection":[],"has_more":false}"#),
        ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
        _ => Reply::json(200, "{}"),
    }
}
