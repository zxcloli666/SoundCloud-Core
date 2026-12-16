use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::server::{Hit, Reply, Trickle};

const USER: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;

#[derive(Default)]
pub struct Shelf {
    pub seconds: HashMap<i64, f32>,
    pub stalled: HashSet<i64>,
    pub trickled: HashMap<i64, Trickle>,
    pub broken: HashSet<i64>,
    pub fresh: HashMap<i64, Value>,
    pub fresh_gate: Option<Arc<Semaphore>>,
    pub audio_gate: Option<Arc<Semaphore>>,
    pub resolved: Option<Value>,
    pub playback: Option<&'static str>,
    pub stuck_after: Option<Duration>,
    pub top_up_delay: Option<Duration>,
    pub related: Option<Value>,
    pub fail_history: Option<u16>,
    pub fail_listened: Option<u16>,
    pub fail_events: Option<u16>,
    pub short_track_min_ms: Option<u64>,
}

pub fn answer(shelf: &Shelf, rows: &AtomicU64, hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if let Some(rest) = path.strip_prefix("/tracks/")
        && rest.ends_with("/stream")
    {
        return Reply::redirect(&format!("/audio/{}", id_in(rest)));
    }
    if let Some(rest) = path.strip_prefix("/tracks/")
        && rest.ends_with("/related")
    {
        return match &shelf.related {
            Some(body) => Reply::json(200, &body.to_string()),
            None => Reply::json(200, r#"{"collection":[]}"#),
        };
    }
    if let Some(rest) = path.strip_prefix("/tracks/")
        && hit.method == "GET"
    {
        let id: i64 = id_in(rest).parse().unwrap_or_default();
        let Some(fresh) = shelf.fresh.get(&id) else {
            return Reply::json(404, "{}");
        };
        let reply = Reply::json(200, &fresh.to_string());
        return match &shelf.fresh_gate {
            Some(gate) => reply.held(gate),
            None => reply,
        };
    }
    if let Some(id) = path.strip_prefix("/audio/") {
        let id: i64 = id.parse().unwrap_or_default();
        if shelf.broken.contains(&id) {
            return Reply::garbage();
        }
        let reply = Reply::audio(shelf.seconds.get(&id).copied().unwrap_or(3.0));
        if shelf.stalled.contains(&id) {
            return reply.after(Duration::from_secs(60));
        }
        if let Some(trickle) = shelf.trickled.get(&id) {
            return reply.trickled(*trickle);
        }
        if let Some(gate) = &shelf.audio_gate {
            return reply.held(gate);
        }
        return reply;
    }
    match (hit.method.as_str(), path) {
        ("POST", "/history") => {
            if let Some(status) = shelf.fail_history {
                return Reply::json(status, "{}");
            }
            let row = rows.fetch_add(1, Ordering::SeqCst) + 1;
            Reply::json(200, &json!({ "id": format!("h{row}") }).to_string())
        }
        ("GET", "/me") => Reply::json(200, USER),
        ("GET", "/resolve") => match &shelf.resolved {
            Some(resolved) => Reply::json(200, &resolved.to_string()),
            None => Reply::json(404, "{}"),
        },
        ("GET", "/verdict") => match shelf.playback {
            Some(role) => Reply::json(
                200,
                &json!({ "roles": { "main": "operational", "playback": role } }).to_string(),
            ),
            None => Reply::json(404, "{}"),
        },
        ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
        (_, "/1/validate-token") => Reply::json(200, r#"{"valid":true,"user_name":"u"}"#),
        (_, "/1/submit-listens") => Reply::json(200, r#"{"status":"ok"}"#),
        ("POST", "/events") => match shelf.fail_events {
            Some(status) => Reply::json(status, "{}"),
            None => Reply::json(200, "{}"),
        },
        ("POST", listened) if listened.starts_with("/history/") => match shelf.fail_listened {
            Some(status) => Reply::json(status, "{}"),
            None => Reply::json(200, "{}"),
        },
        _ => Reply::json(404, "{}"),
    }
}

fn id_in(segment: &str) -> String {
    let encoded = segment.trim_end_matches("/stream");
    let digits: String = encoded
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.chars().rev().collect()
}

pub fn shelf(tracks: &[(i64, f32)]) -> Shelf {
    Shelf {
        seconds: tracks.iter().copied().collect(),
        ..Shelf::default()
    }
}
