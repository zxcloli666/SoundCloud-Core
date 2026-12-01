#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::Notify;

use super::fixtures::room_view_json;
use super::http::Response;
use super::server::{CODES, RoomsBackendState};

pub fn handle_playback(
    code: &str,
    uid: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let update: Value = serde_json::from_str(body).unwrap_or_default();
    let mut guard = state.lock().unwrap();
    let now = guard.now();
    let Some(room) = guard.rooms.get_mut(code) else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    if room.host_id != uid {
        return Response::json(403, json!({ "statusCode": 403, "message": "Forbidden" }));
    }
    let lead_ms = update["leadMs"].as_i64().unwrap_or(0).clamp(0, 3_000);
    room.playback = json!({
        "status": update["status"].as_str().unwrap_or("idle"),
        "track": update.get("track").cloned().unwrap_or(Value::Null),
        "trackUrn": update.get("trackUrn").cloned().unwrap_or(Value::Null),
        "nextTrack": update.get("nextTrack").cloned().unwrap_or(Value::Null),
        "positionMs": update["positionMs"].as_i64().unwrap_or(0),
        "at": now + lead_ms,
        "rate": update["rate"].as_f64().unwrap_or(1.0),
        "crossfadeSec": update["crossfadeSec"].as_u64().unwrap_or(0)
    });
    room.version += 1;
    let view = room_view_json(room, uid, now);
    drop(guard);
    notify.notify_waiters();
    Response::json(200, view)
}

pub async fn handle_ready(
    code: &str,
    uid: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let gate = state.lock().unwrap().ready_gate.clone();
    if let Some(gate) = gate {
        gate.wait().await;
    }
    let payload: Value = serde_json::from_str(body).unwrap_or_default();
    let urn = payload["trackUrn"].as_str().unwrap_or("").to_owned();
    let mut guard = state.lock().unwrap();
    let now = guard.now();
    let Some(room) = guard.rooms.get_mut(code) else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    if let Some(member) = room.members.iter_mut().find(|m| m.user_id == uid)
        && member.ready_urn.as_deref() != Some(&urn)
    {
        member.ready_urn = Some(urn);
        room.version += 1;
    }
    let view = room_view_json(room, uid, now);
    drop(guard);
    notify.notify_waiters();
    Response::json(200, view)
}

pub fn handle_visibility(
    code: &str,
    uid: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let payload: Value = serde_json::from_str(body).unwrap_or_default();
    let public = payload["public"].as_bool().unwrap_or(false);
    let mut guard = state.lock().unwrap();
    let now = guard.now();
    let Some(mut room) = guard.rooms.remove(code) else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    if room.host_id != uid {
        guard.rooms.insert(code.to_owned(), room);
        return Response::json(403, json!({ "statusCode": 403, "message": "Forbidden" }));
    }
    if room.public && !public {
        let next_code = CODES[guard.next_code % CODES.len()].to_owned();
        guard.next_code += 1;
        guard.moved.insert(code.to_owned(), next_code.clone());
        room.code = next_code;
    }
    room.public = public;
    room.version += 1;
    let view = room_view_json(&room, uid, now);
    let final_code = room.code.clone();
    guard.rooms.insert(final_code, room);
    drop(guard);
    notify.notify_waiters();
    Response::json(200, view)
}
