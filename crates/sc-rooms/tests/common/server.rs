#![allow(dead_code)]

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use sc_rooms::clock::WallClock;
use serde_json::{Value, json};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;

use super::fixtures::{auth_user, silent_wav, track_id, track_json};
use super::handlers::{handle_create, handle_join, handle_join_open, handle_leave};
use super::http::read_hit;
pub use super::http::{Hit, PollGate, Response};
use super::queries::{handle_get_room, handle_open_list};
use super::room_ops::{handle_playback, handle_ready, handle_visibility};

pub const CODES: [&str; 6] = ["K7M2QX", "P4R8TW", "N3V6YZ", "B5C9DF", "H2J7KL", "Q8W4MN"];

#[derive(Clone)]
pub struct RoomRecord {
    pub code: String,
    pub host_id: String,
    pub version: u64,
    pub created_at: i64,
    pub public: bool,
    pub title: Option<String>,
    pub members: Vec<MemberRecord>,
    pub online: Vec<String>,
    pub moderators: Vec<String>,
    pub banned: Vec<String>,
    pub playback: Value,
    pub capacity: usize,
    pub star_host: bool,
    pub backdrop: Option<Value>,
}

#[derive(Clone)]
pub struct MemberRecord {
    pub user_id: String,
    pub name: String,
    pub avatar_url: Option<String>,
    pub joined_at: i64,
    pub ready_urn: Option<String>,
}

pub struct RoomsBackendState {
    pub clock: WallClock,
    pub rooms: HashMap<String, RoomRecord>,
    pub moved: HashMap<String, String>,
    pub users: HashMap<String, (String, String)>,
    pub next_code: usize,
    pub poll_gate: Option<PollGate>,
    pub create_gate: Option<PollGate>,
    pub ready_gate: Option<PollGate>,
    pub track_gate: Option<PollGate>,
    pub me_gate: Option<PollGate>,
    pub poll_hold_ms: u64,
    pub fail_polls: usize,
    pub fail_status: u16,
    pub open_status: Option<u16>,
    pub track_seconds: HashMap<i64, f32>,
    pub hits: Vec<Hit>,
}

impl RoomsBackendState {
    pub fn now(&self) -> i64 {
        self.clock.now_ms()
    }
}

impl Default for RoomsBackendState {
    fn default() -> Self {
        Self {
            clock: WallClock::System,
            rooms: HashMap::new(),
            moved: HashMap::new(),
            users: HashMap::from([
                ("tok-host".into(), ("101".into(), "Host".into())),
                ("tok-guest".into(), ("102".into(), "Guest".into())),
                ("tok-other".into(), ("103".into(), "Other".into())),
            ]),
            next_code: 0,
            poll_gate: None,
            create_gate: None,
            ready_gate: None,
            track_gate: None,
            me_gate: None,
            poll_hold_ms: 80,
            fail_polls: 0,
            fail_status: 503,
            open_status: None,
            track_seconds: HashMap::from([(1, 8.0), (2, 8.0), (3, 8.0)]),
            hits: Vec::new(),
        }
    }
}

#[derive(Clone)]
pub struct RoomsServer {
    pub base: String,
    pub state: Arc<Mutex<RoomsBackendState>>,
    pub notify: Arc<Notify>,
}

impl RoomsServer {
    pub async fn start() -> Self {
        Self::start_with(RoomsBackendState::default()).await
    }

    pub async fn start_with(initial: RoomsBackendState) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(initial));
        let notify = Arc::new(Notify::new());
        let s = state.clone();
        let n = notify.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(handle_conn(socket, s.clone(), n.clone()));
            }
        });
        Self {
            base,
            state,
            notify,
        }
    }

    pub fn hits(&self) -> Vec<Hit> {
        self.state.lock().unwrap().hits.clone()
    }

    pub fn count(&self, method: &str, prefix: &str) -> usize {
        self.hits()
            .into_iter()
            .filter(|hit| hit.method == method && hit.path.starts_with(prefix))
            .count()
    }

    pub fn wake(&self) {
        self.notify.notify_waiters();
    }
}

async fn handle_conn(
    mut socket: TcpStream,
    state: Arc<Mutex<RoomsBackendState>>,
    notify: Arc<Notify>,
) {
    let Some(hit) = read_hit(&mut socket).await else {
        return;
    };
    state.lock().unwrap().hits.push(hit.clone());
    let resp = dispatch(&hit, &state, &notify).await;
    let mut head = format!(
        "HTTP/1.1 {} X\r\ncontent-type: {}\r\ncontent-length: {}\r\nconnection: close\r\n",
        resp.status,
        resp.content_type,
        resp.body.len()
    );
    if let Some(loc) = resp.location {
        head.push_str(&format!("location: {loc}\r\n"));
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(&resp.body).await;
    let _ = socket.shutdown().await;
}

async fn dispatch(
    hit: &Hit,
    state: &Arc<Mutex<RoomsBackendState>>,
    notify: &Arc<Notify>,
) -> Response {
    let (path, query) = hit.path.split_once('?').unwrap_or((&hit.path, ""));
    if let Some(rest) = path.strip_prefix("/tracks/") {
        if rest.ends_with("/stream") {
            let id = track_id(rest);
            return Response {
                status: 302,
                content_type: "text/plain",
                body: Vec::new(),
                location: Some(format!("/audio/{id}")),
            };
        }
        let gate = state.lock().unwrap().track_gate.clone();
        if let Some(gate) = gate {
            gate.wait().await;
        }
        let id: i64 = track_id(rest).parse().unwrap_or(1);
        let secs = state
            .lock()
            .unwrap()
            .track_seconds
            .get(&id)
            .copied()
            .unwrap_or(8.0);
        return Response::json(200, track_json(id, secs));
    }
    if let Some(id_str) = path.strip_prefix("/audio/") {
        let id: i64 = id_str.parse().unwrap_or(1);
        let secs = state
            .lock()
            .unwrap()
            .track_seconds
            .get(&id)
            .copied()
            .unwrap_or(8.0);
        return Response {
            status: 200,
            content_type: "audio/wav",
            body: silent_wav(secs),
            location: None,
        };
    }
    if hit.method == "POST"
        && (path == "/history" || path == "/events" || path.starts_with("/history/"))
    {
        return Response::json(200, json!({ "id": "h1" }));
    }
    if hit.method == "GET" && path == "/me" {
        let gate = state.lock().unwrap().me_gate.clone();
        if let Some(gate) = gate {
            gate.wait().await;
        }
        let Some((uid, name)) = auth_user(hit, state) else {
            return Response::json(401, json!({ "statusCode": 401, "message": "Unauthorized" }));
        };
        return Response::json(
            200,
            json!({
                "id": uid.parse::<i64>().unwrap_or(1),
                "urn": format!("soundcloud:users:{uid}"),
                "username": name
            }),
        );
    }

    let Some((uid, default_name)) = auth_user(hit, state) else {
        return Response::json(401, json!({ "statusCode": 401, "message": "Unauthorized" }));
    };

    if hit.method == "POST" && path == "/rooms" {
        return handle_create(&uid, &default_name, &hit.body, state, notify).await;
    }
    if hit.method == "GET" && path == "/rooms/public" {
        return handle_open_list(&uid, state);
    }
    if hit.method == "POST"
        && let Some(host_id) = path
            .strip_prefix("/rooms/public/")
            .and_then(|rest| rest.strip_suffix("/members"))
    {
        return handle_join_open(host_id, &uid, &default_name, &hit.body, state, notify);
    }
    if let Some(rest) = path.strip_prefix("/rooms/") {
        let parts: Vec<&str> = rest.split('/').collect();
        match (hit.method.as_str(), parts.as_slice()) {
            ("GET", [code]) => return handle_get_room(code, query, &uid, state, notify).await,
            ("POST", [code, "members"]) => {
                return handle_join(code, &uid, &default_name, &hit.body, state, notify);
            }
            ("DELETE", [code, "members", "me"]) => {
                return handle_leave(code, &uid, state, notify);
            }
            ("PUT", [code, "playback"]) => {
                return handle_playback(code, &uid, &hit.body, state, notify);
            }
            ("PUT", [code, "ready"]) => {
                return handle_ready(code, &uid, &hit.body, state, notify).await;
            }
            ("PUT", [code, "visibility"]) => {
                return handle_visibility(code, &uid, &hit.body, state, notify);
            }
            _ => {}
        }
    }
    Response::json(404, json!({ "statusCode": 404, "message": "Not found" }))
}
