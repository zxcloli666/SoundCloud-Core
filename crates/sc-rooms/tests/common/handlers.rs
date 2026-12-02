#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tokio::sync::Notify;

use super::fixtures::room_view_json;
use super::http::Response;
use super::server::{CODES, MemberRecord, RoomRecord, RoomsBackendState};

pub async fn handle_create(
    uid: &str,
    default_name: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let gate = state.lock().unwrap().create_gate.clone();
    if let Some(gate) = gate {
        gate.wait().await;
    }
    let payload: Value = serde_json::from_str(body).unwrap_or_default();
    let public = payload["public"].as_bool().unwrap_or(false);
    let title = payload["title"].as_str().map(str::to_owned);
    let name = payload["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_name)
        .to_owned();
    let mut guard = state.lock().unwrap();
    let code = CODES[guard.next_code % CODES.len()].to_owned();
    guard.next_code += 1;
    let now = guard.now();
    let room = RoomRecord {
        code: code.clone(),
        host_id: uid.to_owned(),
        version: 1,
        created_at: now,
        public,
        title,
        members: vec![MemberRecord {
            user_id: uid.to_owned(),
            name,
            avatar_url: None,
            joined_at: now,
            ready_urn: None,
        }],
        online: vec![uid.to_owned()],
        moderators: Vec::new(),
        banned: Vec::new(),
        playback: json!({
            "status": "idle",
            "track": null,
            "trackUrn": null,
            "nextTrack": null,
            "positionMs": 0,
            "at": 0,
            "rate": 1.0,
            "crossfadeSec": 0
        }),
        capacity: 10,
        star_host: false,
        backdrop: None,
    };
    let view = room_view_json(&room, uid, now);
    guard.rooms.insert(code, room);
    drop(guard);
    notify.notify_waiters();
    Response::json(201, view)
}

pub fn handle_join_open(
    host_id: &str,
    uid: &str,
    default_name: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let code = {
        let guard = state.lock().unwrap();
        guard
            .rooms
            .values()
            .find(|r| r.public && r.host_id == host_id)
            .map(|r| r.code.clone())
    };
    let Some(code) = code else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    handle_join(&code, uid, default_name, body, state, notify)
}

pub fn handle_join(
    code: &str,
    uid: &str,
    default_name: &str,
    body: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let payload: Value = serde_json::from_str(body).unwrap_or_default();
    let name = payload["name"]
        .as_str()
        .filter(|s| !s.is_empty())
        .unwrap_or(default_name)
        .to_owned();
    let mut guard = state.lock().unwrap();
    let now = guard.now();
    let Some(room) = guard.rooms.get_mut(code) else {
        return Response::json(
            404,
            json!({ "statusCode": 404, "message": "Room not found" }),
        );
    };
    if room.banned.iter().any(|b| b == uid) {
        return Response::json(
            403,
            json!({ "statusCode": 403, "code": "room_banned", "message": "Banned" }),
        );
    }
    if !room.members.iter().any(|m| m.user_id == uid) {
        if room.members.len() >= room.capacity {
            return Response::json(
                409,
                json!({ "statusCode": 409, "code": "room_full", "message": "Full" }),
            );
        }
        room.members.push(MemberRecord {
            user_id: uid.to_owned(),
            name,
            avatar_url: None,
            joined_at: now,
            ready_urn: None,
        });
    }
    if !room.online.iter().any(|id| id == uid) {
        room.online.push(uid.to_owned());
    }
    room.version += 1;
    let view = room_view_json(room, uid, now);
    drop(guard);
    notify.notify_waiters();
    Response::json(200, view)
}

pub fn handle_leave(
    code: &str,
    uid: &str,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let mut guard = state.lock().unwrap();
    let target = guard
        .moved
        .get(code)
        .cloned()
        .unwrap_or_else(|| code.to_owned());
    let should_end = match guard.rooms.get_mut(&target) {
        None => false,
        Some(room) => {
            if room.members.len() <= 1 {
                true
            } else if room.host_id == uid {
                let heir = room
                    .members
                    .iter()
                    .find(|m| m.user_id != uid && room.online.iter().any(|id| id == &m.user_id))
                    .map(|m| m.user_id.clone());
                match heir {
                    Some(next_host) => {
                        room.host_id = next_host;
                        room.members.retain(|m| m.user_id != uid);
                        room.online.retain(|id| id != uid);
                        room.version += 1;
                        false
                    }
                    None => true,
                }
            } else {
                room.members.retain(|m| m.user_id != uid);
                room.online.retain(|id| id != uid);
                room.version += 1;
                false
            }
        }
    };
    if should_end {
        guard.rooms.remove(&target);
    }
    drop(guard);
    notify.notify_waiters();
    Response::empty(204)
}
