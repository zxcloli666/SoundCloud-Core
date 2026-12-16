use std::collections::HashMap;

use serde::Deserialize;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;

use super::http::{empty, json_reply};
use super::stage::Stage;
use super::{Kind, Reply, Shared};

#[derive(Deserialize)]
pub(super) struct Size {
    pub(super) size: usize,
}

pub(super) fn create(relay: &Shared, kind: Kind, size: usize) -> Reply {
    if kind == Kind::Old {
        return empty(404);
    }
    let mut relay = relay.lock().unwrap();
    if let Some(status) = relay.stage_refusal {
        return empty(status);
    }
    relay.sweep();
    relay.stages_opened += 1;
    let id = format!("stage-{}", relay.stages_opened);
    let stage = Stage::new(size);
    let answer = stage.answer(&id);
    relay.stages.insert(id, stage);
    json_reply(answer)
}

pub(super) async fn put(
    socket: &mut TcpStream,
    relay: Shared,
    kind: Kind,
    id: String,
    query: HashMap<String, String>,
    leftover: Vec<u8>,
    content_len: usize,
) -> Reply {
    if kind == Kind::Old {
        return empty(404);
    }
    if kind == Kind::Vanishes {
        relay.lock().unwrap().stages.clear();
    }
    let hook = {
        let mut relay = relay.lock().unwrap();
        relay.parts += 1;
        relay.on_part.take()
    };
    if let Some(hook) = hook {
        hook();
    }
    let mut at: usize = query.get("at").and_then(|at| at.parse().ok()).unwrap_or(0);
    let mut remaining = content_len;
    if !leftover.is_empty() {
        let take = leftover.len().min(remaining);
        if let Some(reply) = write_chunk(&relay, &id, at, &leftover[..take]) {
            return reply;
        }
        at += take;
        remaining -= take;
    }
    let mut buf = [0u8; 4096];
    while remaining > 0 {
        let want = remaining.min(buf.len());
        let read = match socket.read(&mut buf[..want]).await {
            Ok(0) | Err(_) => return empty(400),
            Ok(read) => read,
        };
        if let Some(reply) = write_chunk(&relay, &id, at, &buf[..read]) {
            return reply;
        }
        at += read;
        remaining -= read;
    }
    status(&relay, &id)
}

fn write_chunk(relay: &Shared, id: &str, at: usize, bytes: &[u8]) -> Option<Reply> {
    let mut relay = relay.lock().unwrap();
    let Some(stage) = relay.stage(id) else {
        return Some(empty(404));
    };
    if at + bytes.len() > stage.bytes.len() {
        return Some(empty(413));
    }
    stage.write(at, bytes);
    None
}

pub(super) fn status(relay: &Shared, id: &str) -> Reply {
    match relay.lock().unwrap().stage(id) {
        Some(stage) => json_reply(stage.answer(id)),
        None => empty(404),
    }
}
