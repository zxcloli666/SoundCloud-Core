use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::testing::{Gate, Hit, Reply, Server};
use sc_import::Endpoints;
use serde_json::{Value, json};
use tokio::time::timeout;

use super::helpers::base_reply;

pub const PLAYLIST_URN: &str = "soundcloud:playlists:50";

#[derive(Clone, Default)]
pub struct Playlists {
    pub tracks: Arc<Mutex<Vec<String>>>,
    pub adds: Arc<AtomicUsize>,
}

pub fn playlist_reply(hit: &Hit, world: &Playlists) -> Option<Reply> {
    let path = hit.path.split('?').next().unwrap_or("");
    let encoded = "soundcloud%3Aplaylists%3A50";
    match (hit.method.as_str(), path) {
        ("POST", "/playlists") => Some(Reply::json(
            200,
            r#"{"urn":"soundcloud:playlists:50","title":"Yandex Music","track_count":1,"artwork_url":null,"permalink_url":"https://sc/p50","user":{"username":"Tester"}}"#,
        )),
        ("GET", p) if p == format!("/playlists/{encoded}") => {
            Some(Reply::json(200, r#"{"title":"Yandex Music"}"#))
        }
        ("GET", p) if p == format!("/playlists/{encoded}/tracks") => {
            let items: Vec<Value> = world
                .tracks
                .lock()
                .unwrap()
                .iter()
                .map(|urn| json!({ "urn": urn }))
                .collect();
            Some(Reply::json(
                200,
                &json!({ "collection": items, "has_more": false }).to_string(),
            ))
        }
        ("POST", p) if p == format!("/playlists/{encoded}/tracks") => {
            let body: Value = serde_json::from_str(&hit.body).unwrap();
            if let Some(urn) = body["add"].as_str() {
                world.tracks.lock().unwrap().push(urn.to_string());
            }
            world.adds.fetch_add(1, Ordering::SeqCst);
            Some(Reply::json(200, "{}"))
        }
        _ => None,
    }
}

pub struct YmWorld {
    pub server: Server,
    pub likes: Arc<Mutex<Vec<u32>>>,
    pub hold: Arc<AtomicBool>,
    pub gate: Gate,
}

impl YmWorld {
    pub async fn start(token: &'static str) -> Self {
        let likes: Arc<Mutex<Vec<u32>>> = Arc::new(Mutex::new(vec![1]));
        let hold = Arc::new(AtomicBool::new(false));
        let gate = Gate::closed();
        let (likes_ref, hold_ref, gate_ref) = (likes.clone(), hold.clone(), gate.clone());
        let server = Server::start(move |hit| {
            if hit.header("authorization") != Some(&format!("OAuth {token}")) {
                return Reply::json(401, "{}");
            }
            match hit.path.as_str() {
                "/account/status" => Reply::json(200, r#"{"result":{"account":{"uid":7}}}"#),
                "/users/7/likes/tracks" => {
                    let ids: Vec<Value> = likes_ref
                        .lock()
                        .unwrap()
                        .iter()
                        .map(|id| json!({ "id": id.to_string(), "timestamp": format!("2024-01-{id:02}T00:00:00+00:00") }))
                        .collect();
                    let reply = Reply::json(
                        200,
                        &json!({ "result": { "library": { "tracks": ids } } }).to_string(),
                    );
                    if hold_ref.load(Ordering::SeqCst) {
                        reply.until(&gate_ref)
                    } else {
                        reply
                    }
                }
                path if path.starts_with("/tracks?trackIds=") => {
                    let items: Vec<Value> = (1..=9)
                        .map(|id| json!({ "id": id.to_string(), "title": format!("T{id}"), "artists": [{ "name": "A" }] }))
                        .collect();
                    Reply::json(200, &json!({ "result": items }).to_string())
                }
                _ => Reply::json(404, "{}"),
            }
        })
        .await;
        Self {
            server,
            likes,
            hold,
            gate,
        }
    }

    pub fn endpoints(&self) -> Endpoints {
        Endpoints {
            yandex: self.server.base.clone(),
            ..Endpoints::default()
        }
    }
}

pub async fn sync_api(world: Playlists, premium: bool) -> Server {
    Server::start(move |hit| {
        playlist_reply(hit, &world).unwrap_or_else(|| base_reply(hit, premium))
    })
    .await
}

pub async fn wait_hits(server: &Server, path: &str, count: usize) {
    timeout(Duration::from_secs(10), async {
        while server.count(path) < count {
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{path} never reached {count} hits"));
}
