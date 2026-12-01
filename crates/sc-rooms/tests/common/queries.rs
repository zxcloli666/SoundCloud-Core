#![allow(dead_code)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::sync::Notify;

use super::fixtures::{query_param, room_view_json};
use super::http::Response;
use super::server::RoomsBackendState;

pub fn handle_open_list(uid: &str, state: &Arc<Mutex<RoomsBackendState>>) -> Response {
    let guard = state.lock().unwrap();
    if let Some(status) = guard.open_status {
        return Response::json(status, json!({ "statusCode": status, "message": "err" }));
    }
    let collection: Vec<Value> = guard
        .rooms
        .values()
        .filter(|room| room.public && room.host_id != uid && !room.banned.iter().any(|b| b == uid))
        .map(|room| {
            let host = room.members.iter().find(|m| m.user_id == room.host_id);
            let track = room.playback["track"].as_object().map(|t| {
                json!({
                    "title": t.get("title").and_then(Value::as_str).unwrap_or(""),
                    "artist": t.get("user").and_then(|u| u.get("username")).and_then(Value::as_str),
                    "artworkUrl": t.get("artwork_url").and_then(Value::as_str)
                })
            });
            json!({
                "hostId": room.host_id,
                "title": room.title,
                "hostName": host.map_or("", |m| m.name.as_str()),
                "hostAvatarUrl": null,
                "status": room.playback["status"],
                "track": track,
                "listeners": room.online.len(),
                "capacity": room.capacity,
                "full": room.members.len() >= room.capacity,
                "starHost": false,
                "cover": null,
                "backdrop": null,
                "createdAt": room.created_at
            })
        })
        .collect();
    Response::json(200, json!({ "collection": collection }))
}

pub async fn handle_get_room(
    code: &str,
    query: &str,
    uid: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let since = query_param(query, "since").and_then(|v| v.parse::<u64>().ok());
    let follow = query_param(query, "follow").is_some_and(|v| v == "true");

    if since.is_some() {
        let fail_status = {
            let mut guard = state.lock().unwrap();
            if guard.fail_polls > 0 {
                guard.fail_polls -= 1;
                Some(guard.fail_status)
            } else {
                None
            }
        };
        if let Some(status) = fail_status {
            return Response::json(status, json!({ "statusCode": status, "message": "busy" }));
        }
    }

    let (gate, hold_ms) = {
        let guard = state.lock().unwrap();
        (
            since.and_then(|_| guard.poll_gate.clone()),
            guard.poll_hold_ms,
        )
    };

    if let Some(since_ver) = since {
        let notified = notify.notified();
        tokio::pin!(notified);
        let needs_wait = {
            let guard = state.lock().unwrap();
            guard.rooms.get(code).is_some_and(|room| {
                room.version == since_ver && room.members.iter().any(|m| m.user_id == uid)
            })
        };
        if needs_wait {
            if let Some(gate) = gate {
                tokio::select! {
                    () = notified => {}
                    () = gate.wait() => {}
                }
            } else {
                tokio::select! {
                    () = notified => {}
                    () = tokio::time::sleep(Duration::from_millis(hold_ms)) => {}
                }
            }
        }
    }

    let guard = state.lock().unwrap();
    let now = guard.now();
    let target_code = if guard.rooms.contains_key(code) {
        code.to_owned()
    } else if follow && let Some(moved) = guard.moved.get(code) {
        moved.clone()
    } else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    let Some(room) = guard.rooms.get(&target_code) else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    if !room.members.iter().any(|m| m.user_id == uid) {
        return Response::json(
            404,
            json!({ "statusCode": 404, "code": "room_not_member", "message": "Not member" }),
        );
    }
    Response::json(200, room_view_json(room, uid, now))
}
