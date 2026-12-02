#![allow(dead_code)]

use serde_json::{Value, json};

use super::server::{Hit, RoomRecord, RoomsBackendState};

pub fn room_view_json(room: &RoomRecord, viewer: &str, now: i64) -> Value {
    let members: Vec<Value> = room
        .members
        .iter()
        .map(|m| {
            json!({
                "userId": m.user_id,
                "name": m.name,
                "avatarUrl": m.avatar_url,
                "joinedAt": m.joined_at,
                "readyUrn": m.ready_urn
            })
        })
        .collect();
    let can_mod = room.host_id == viewer || room.moderators.iter().any(|id| id == viewer);
    let mut view = json!({
        "code": room.code,
        "hostId": room.host_id,
        "version": room.version,
        "createdAt": room.created_at,
        "members": members,
        "playback": room.playback,
        "public": room.public,
        "title": room.title,
        "chatId": null,
        "chatEnabled": true,
        "moderators": room.moderators,
        "muted": [],
        "slowModeS": if room.public { 3 } else { 0 },
        "links": true,
        "perks": { "starHost": room.star_host, "capacity": room.capacity, "modsMax": 3 },
        "cover": null,
        "roomImages": if room.public { "mods" } else { "members" },
        "backdrop": room.backdrop,
        "backdropCooldownUntil": null,
        "online": room.online,
        "serverNow": now
    });
    if can_mod {
        view["banned"] = json!(room.banned);
    }
    view
}

pub fn auth_user(
    hit: &Hit,
    state: &std::sync::Arc<std::sync::Mutex<RoomsBackendState>>,
) -> Option<(String, String)> {
    let token = hit.header("x-session-id")?;
    state.lock().unwrap().users.get(token).cloned()
}

pub fn query_param<'a>(query: &'a str, key: &str) -> Option<&'a str> {
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == key)
        .map(|(_, v)| v)
}

pub fn track_id(rest: &str) -> String {
    let trimmed = rest.trim_end_matches("/stream");
    let digits: String = trimmed
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.chars().rev().collect()
}

pub fn track_json(id: i64, seconds: f32) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": (seconds * 1000.0) as u32,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" }
    })
}

pub fn silent_wav(seconds: f32) -> Vec<u8> {
    let rate = 44_100u32;
    let frames = (rate as f32 * seconds) as usize;
    let data_len = (frames * 4) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + data_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(rate.to_le_bytes());
    bytes.extend((rate * 4).to_le_bytes());
    bytes.extend(4u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data_len.to_le_bytes());
    bytes.resize(44 + data_len as usize, 0);
    bytes
}
