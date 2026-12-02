#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, app_builder_with, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Change};
use sc_auth::Auth;
use sc_cache::{Bases, Prefs};
use sc_library::{Deps, Library};
use sc_lyrics::{Lyrics, Parts, Timing};
use sc_model::Track;
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::watch;

pub const ME: &str = "soundcloud:users:7";
const ME_JSON: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;
const HANG: Duration = Duration::from_secs(600);

#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<HashMap<String, VecDeque<Reply>>>>);

impl Script {
    pub fn on(self, key: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), replies.into_iter().collect());
        self
    }

    pub fn put(&self, key: &str, replies: impl IntoIterator<Item = Reply>) {
        self.0
            .lock()
            .unwrap()
            .insert(key.to_string(), replies.into_iter().collect());
    }

    fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let keys = [
            format!("{} {}", hit.method, hit.path),
            format!("{} {path}", hit.method),
            hit.path.clone(),
            path.to_string(),
        ];
        let mut rules = self.0.lock().unwrap();
        let Some(key) = keys.iter().find(|key| rules.contains_key(*key)) else {
            return Reply::json(200, "{}");
        };
        let queue = rules.get_mut(key).unwrap();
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
    pub lyrics: Lyrics,
    pub player: Player,
    pub auth: Auth,
    pub settings: SettingsHandle,
    pub library: Library,
    pub server: Server,
    pub script: Script,
    pub root: std::path::PathBuf,
}

pub fn timing() -> Timing {
    Timing {
        retry: Duration::from_millis(5),
        poll_fast: Duration::from_millis(10),
        poll_fast_window: Duration::from_secs(60),
        poll_slow: Duration::from_millis(10),
        poll_limit: Duration::from_secs(120),
        background: Duration::from_millis(10),
        own_retry: Duration::from_millis(10),
        find_debounce: Duration::from_millis(10),
        find_fresh: Duration::from_secs(300),
    }
}

pub async fn rig(script: Script) -> (Rig, TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let rig = open(dir.path(), script, timing()).await;
    (rig, dir)
}

pub async fn open(root: &Path, script: Script, timing: Timing) -> Rig {
    let script = script
        .on("/me", [ok(ME_JSON)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let server = {
        let script = script.clone();
        Server::start(move |hit| script.answer(hit)).await
    };
    let files = Server::start(|_| Reply::json(200, "{}").after(HANG)).await;
    let status = Server::closed().await;
    let net = net(root);
    let api = Api::new(net.clone(), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder_with(root, Arc::new(ScriptedPicker::default()));
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, player_timing()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    std::mem::forget(prefs);
    let cache = sc_cache::register(
        &mut builder,
        sc_cache::Deps {
            net,
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: bases(&files.base),
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: player.playing(),
        },
    )
    .unwrap();
    let library = sc_library::register(
        &mut builder,
        Deps {
            store: store.clone(),
            api: api.clone(),
            auth: auth.clone(),
            player: player.clone(),
            settings: settings.clone(),
            cache,
            timing: library_timing(),
            notifier: None,
        },
    )
    .unwrap();
    let lyrics = sc_lyrics::register(
        &mut builder,
        &store,
        Parts {
            api,
            auth: auth.clone(),
            player: player.clone(),
            settings: settings.clone(),
            library: library.clone(),
            timing,
        },
    )
    .unwrap();
    Rig {
        app: builder.build(),
        lyrics,
        player,
        auth,
        settings,
        library,
        server,
        script,
        root: root.to_path_buf(),
    }
}

fn bases(files: &str) -> Bases {
    Bases {
        api: files.to_string(),
        api_star: files.to_string(),
        stream: files.to_string(),
        stream_star: files.to_string(),
        storage: files.to_string(),
        storage_star: files.to_string(),
    }
}

fn player_timing() -> sc_player::Timing {
    sc_player::Timing {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: HANG,
        resync: Duration::from_secs(1),
        taste_wait: HANG,
    }
}

fn library_timing() -> sc_library::Timing {
    sc_library::Timing {
        sweep: HANG,
        recheck: HANG,
        sync_poll: HANG,
        ..sc_library::Timing::default()
    }
}

pub fn write_old(root: &Path, file: &str, version: u32, state: Value) {
    let dir = root.join("data");
    fs::create_dir_all(&dir).unwrap();
    let body = json!({ "state": state, "version": version });
    fs::write(dir.join(file), body.to_string()).unwrap();
}

pub fn ok(body: &str) -> Reply {
    Reply::json(200, body)
}

pub fn status(code: u16) -> Reply {
    Reply::json(code, &json!({ "code": "failed" }).to_string())
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

pub fn encoded(urn: &str) -> String {
    urn.replace(':', "%3A")
}

pub fn lyrics_path(id: i64) -> String {
    format!("/lyrics/{}", encoded(&urn(id)))
}

pub fn own_path(id: i64) -> String {
    format!("{}/own", lyrics_path(id))
}

pub fn found(lrc: &str) -> Reply {
    ok(&json!({
        "scTrackId": "x",
        "syncedLrc": lrc,
        "plainText": null,
        "source": "lrclib",
        "language": "en",
        "languageConfidence": 0.9,
        "status": "found",
    })
    .to_string())
}

pub fn plain(text: &str) -> Reply {
    ok(
        &json!({ "plainText": text, "syncedLrc": null, "source": "genius", "status": "found" })
            .to_string(),
    )
}

pub fn pending() -> Reply {
    ok(
        &json!({ "plainText": null, "syncedLrc": null, "source": "none", "status": "pending" })
            .to_string(),
    )
}

pub fn saved(lrc: &str) -> Reply {
    ok(&json!({
        "syncedLrc": lrc,
        "plainText": null,
        "source": "user",
        "status": "found",
        "own": true,
    })
    .to_string())
}

pub const SONG: &str = "[00:10.00]first\n[00:20.00]second\n[00:30.00]third";

pub fn track(id: i64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": 180000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub fn comment(id: i64, stamp: Option<u32>, body: &str) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:comments:{id}"),
        "body": body,
        "created_at": "2026-11-30T10:00:00Z",
        "timestamp": stamp,
        "track_id": 1,
        "user": { "id": 9, "urn": "soundcloud:users:9", "username": "fan" },
    })
}

pub fn comments_page(items: Vec<Value>) -> Reply {
    ok(&json!({ "collection": items, "has_more": false }).to_string())
}

impl Rig {
    pub async fn sign_in(&self) {
        self.auth.set_session("t").await.unwrap();
        self.until("the user is known", || self.auth.session().user.is_some())
            .await;
    }

    pub fn play(&self, id: i64) {
        self.player.play(track(id), Some(vec![track(id)]), None);
        self.player.set_clock(0.0, false);
    }

    pub fn at(&self, secs: f64, running: bool) {
        self.player.set_clock(secs, running);
    }

    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app.dispatch(method, args).await.unwrap()
    }

    pub async fn fail(&self, method: &str, args: Value) -> String {
        self.app.dispatch(method, args).await.unwrap_err().code
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.app
            .store()
            .get(key)
            .map(|slice| Value::clone(&slice.value))
    }

    pub fn entry(&self, id: i64) -> Value {
        self.get(&format!("lyrics:{}", urn(id)))
            .unwrap_or(Value::Null)
    }

    pub fn edit(&self, id: i64) -> String {
        self.lyrics.edit_text(&urn(id))
    }

    pub fn active(&self) -> Value {
        self.get("lyrics.active").unwrap()
    }

    pub fn keys(&self, prefix: &str) -> Vec<String> {
        self.app
            .snapshot(&[prefix.to_string()])
            .slices
            .iter()
            .map(|slice| slice.key.to_string())
            .collect()
    }

    pub fn changes(&self) -> Receiver<Change> {
        self.app.store().bus().subscribe()
    }

    pub async fn until(&self, what: &str, check: impl Fn() -> bool) {
        let mut changes = self.changes();
        loop {
            if check() {
                return;
            }
            match tokio::time::timeout(Duration::from_secs(30), changes.recv()).await {
                Ok(_) => {}
                Err(_) => panic!("never settled: {what}"),
            }
        }
    }

    pub async fn status_is(&self, id: i64, status: &str) {
        self.until(&format!("track {id} is {status}"), || {
            self.entry(id)["status"] == status
        })
        .await;
    }

    pub async fn line_is(&self, line: Option<usize>) {
        let want = line.map_or(Value::Null, |line| json!(line));
        self.until(&format!("the active line is {line:?}"), || {
            self.active()["line"] == want
        })
        .await;
    }
}

pub fn writes(changes: &mut Receiver<Change>, key: &str) -> usize {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter(|change| matches!(change, Change::Slice(slice) if &*slice.key == key))
        .count()
}

pub fn notices(changes: &mut Receiver<Change>) -> Vec<Value> {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter_map(|change| match change {
            Change::Event(event) if &*event.name == "lyrics.notice" => {
                Some(Value::clone(&event.payload))
            }
            _ => None,
        })
        .collect()
}

impl Rig {
    pub async fn notice(&self, changes: &mut Receiver<Change>) -> Value {
        loop {
            match tokio::time::timeout(Duration::from_secs(30), changes.recv()).await {
                Ok(Ok(Change::Event(event))) if &*event.name == "lyrics.notice" => {
                    return Value::clone(&event.payload);
                }
                Ok(_) => {}
                Err(_) => panic!("no notice came"),
            }
        }
    }

    pub async fn hits_of(
        &self,
        method: &str,
        path: &str,
        count: usize,
    ) -> Vec<sc_api::testing::Hit> {
        let found = || {
            self.server
                .hits()
                .into_iter()
                .filter(|hit| hit.method == method && hit.path == path)
                .collect::<Vec<_>>()
        };
        let waiting = async {
            while found().len() < count {
                tokio::task::yield_now().await;
            }
        };
        if tokio::time::timeout(Duration::from_secs(30), waiting)
            .await
            .is_err()
        {
            panic!("never settled: {count} {method} {path}");
        }
        found()
    }
}
