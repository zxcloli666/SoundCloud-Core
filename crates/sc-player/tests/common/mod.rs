#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, app_builder, endpoints, net};
use sc_app::{App, Change};
use sc_model::Track;
use sc_player::{Player, PlayerEvent, Timing, register};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::time::{Instant, timeout_at};

#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<HashMap<String, VecDeque<Reply>>>>);

impl Script {
    pub fn on(self, path: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.0
            .lock()
            .unwrap()
            .insert(path.to_string(), replies.into_iter().collect());
        self
    }

    pub async fn serve(&self) -> Server {
        let script = self.clone();
        Server::start(move |hit| script.answer(hit)).await
    }

    fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let mut paths = self.0.lock().unwrap();
        let Some(queue) = paths.get_mut(path) else {
            return Reply::json(200, "{}");
        };
        if queue.len() > 1 {
            return queue.pop_front().unwrap();
        }
        queue
            .front()
            .cloned()
            .unwrap_or_else(|| Reply::json(200, "{}"))
    }
}

pub struct Rig {
    pub app: App,
    pub player: Player,
    pub server: Server,
    pub dir: TempDir,
}

pub fn timing() -> Timing {
    Timing {
        source_retries: vec![Duration::from_millis(10), Duration::from_millis(10)],
        top_up_delay: Duration::from_secs(3600),
        resync: Duration::from_secs(1),
    }
}

pub async fn rig(script: Script) -> Rig {
    rig_with(script, timing()).await
}

pub async fn rig_with(script: Script, timing: Timing) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let server = script.serve().await;
    let (app, player) = open(dir.path(), &server, timing).await;
    Rig {
        app,
        player,
        server,
        dir,
    }
}

pub async fn open(root: &Path, server: &Server, timing: Timing) -> (App, Player) {
    let status = Server::closed().await;
    let api = Api::new(net(root), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(root);
    sc_settings::register(&mut builder, &store).unwrap();
    let player = register(&mut builder, &store, &api, timing).unwrap();
    (builder.build(), player)
}

impl Rig {
    pub async fn settings(&self, patch: Value) {
        self.app.dispatch("settings.patch", patch).await.unwrap();
    }

    pub fn hits(&self, path: &str) -> usize {
        self.server.count(path)
    }
}

pub fn track(id: i64) -> Track {
    serde_json::from_value(track_json(id)).unwrap()
}

pub fn track_json(id: i64) -> Value {
    json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": 180000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    })
}

pub fn tracks(ids: impl IntoIterator<Item = i64>) -> Vec<Track> {
    ids.into_iter().map(track).collect()
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

pub fn ids(tracks: &[Arc<Track>]) -> Vec<i64> {
    tracks.iter().map(|track| track.id).collect()
}

pub fn current(player: &Player) -> Option<i64> {
    player.current().map(|track| track.id)
}

pub fn page(ids: impl IntoIterator<Item = i64>, more: bool) -> Reply {
    let collection: Vec<Value> = ids.into_iter().map(track_json).collect();
    Reply::json(
        200,
        &json!({ "collection": collection, "has_more": more }).to_string(),
    )
}

pub fn wave(ids: impl IntoIterator<Item = i64>) -> Reply {
    let results: Vec<Value> = ids
        .into_iter()
        .map(|id| json!({ "id": id, "urn": urn(id), "track": track_json(id) }))
        .collect();
    Reply::json(200, &json!({ "tracks": results, "cursor": "" }).to_string())
}

pub fn status(code: u16) -> Reply {
    Reply::json(code, r#"{"error":"test"}"#)
}

pub fn wave_path(id: i64) -> String {
    format!("/recommendations/wave/from-track/soundcloud%3Atracks%3A{id}")
}

pub fn related_path(id: i64) -> String {
    format!("/tracks/soundcloud%3Atracks%3A{id}/related")
}

pub fn drain(events: &mut Receiver<PlayerEvent>) -> Vec<PlayerEvent> {
    std::iter::from_fn(|| events.try_recv().ok()).collect()
}

pub async fn expect(
    events: &mut Receiver<PlayerEvent>,
    what: &str,
    check: impl Fn(&PlayerEvent) -> bool,
) -> PlayerEvent {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        match timeout_at(deadline, events.recv()).await {
            Ok(Ok(event)) if check(&event) => return event,
            Ok(Ok(_)) => continue,
            _ => panic!("no event: {what}"),
        }
    }
}

pub fn ui_events(changes: &mut Receiver<Change>) -> Vec<(String, Value)> {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter_map(|change| match change {
            Change::Event(event) => Some((event.name.to_string(), Value::clone(&event.payload))),
            Change::Slice(_) => None,
        })
        .collect()
}

pub fn slice(app: &App, key: &str) -> Value {
    Value::clone(&app.store().get(key).expect(key).value)
}

pub fn family(app: &App) -> Vec<String> {
    app.snapshot(&["track:".to_string()])
        .slices
        .iter()
        .map(|slice| slice.key.to_string())
        .collect()
}

pub async fn settle(what: &str, check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never settled: {what}");
}

pub async fn quiet(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}
