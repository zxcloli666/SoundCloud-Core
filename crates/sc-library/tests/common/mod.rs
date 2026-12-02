#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, app_builder_with, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Builder, Change};
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, Prefs};
use sc_library::{Deps, Library, Timing};
use sc_model::Track;
use sc_notify::{Alert, ClickHandler, Notifier};
use sc_player::{Pace, Parts, Player};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::watch;

pub const ME: &str = "soundcloud:users:7";
pub const ME_JSON: &str =
    r#"{"id":7,"urn":"soundcloud:users:7","username":"loli","likes_count":10}"#;
pub const LIKES_FIRST: &str = "/me/likes/tracks?limit=50&page=0";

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

    pub fn fallback(self, key: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        let known = self.0.lock().unwrap().contains_key(key);
        if known { self } else { self.on(key, replies) }
    }

    pub async fn serve(&self) -> Server {
        let script = self.clone();
        Server::start(move |hit| script.answer(hit)).await
    }

    async fn files(&self) -> Server {
        let script = self.clone();
        Server::start(move |hit| {
            if hit.path.starts_with("/resolve") {
                script.answer(hit)
            } else {
                Reply::json(200, "{}").after(HANG)
            }
        })
        .await
    }

    fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let keys = [
            format!("{} {}", hit.method, hit.path),
            hit.path.clone(),
            format!("{} {path}", hit.method),
            path.to_string(),
        ];
        let mut paths = self.0.lock().unwrap();
        let Some(key) = keys.iter().find(|key| paths.contains_key(*key)) else {
            return Reply::json(200, "{}");
        };
        let Some(queue) = paths.get_mut(key) else {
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

#[derive(Default)]
pub struct TestNotifier {
    shown: watch::Sender<Vec<Alert>>,
    handlers: Mutex<Vec<ClickHandler>>,
}

impl TestNotifier {
    pub fn shown(&self) -> Vec<Alert> {
        self.shown.borrow().clone()
    }

    pub async fn wait(&self, what: &str, count: usize) -> Vec<Alert> {
        let mut rx = self.shown.subscribe();
        tokio::time::timeout(
            Duration::from_secs(30),
            rx.wait_for(|list| list.len() >= count),
        )
        .await
        .unwrap_or_else(|_| panic!("{what}: alerts {:?}", self.shown()))
        .unwrap()
        .clone()
    }
}

impl Notifier for TestNotifier {
    fn show(&self, alert: Alert) {
        self.shown.send_modify(|list| list.push(alert));
    }

    fn on_click(&self, handler: ClickHandler) {
        self.handlers.lock().unwrap().push(handler);
    }

    fn clicked(&self, id: &str) {
        let handlers = self.handlers.lock().unwrap().clone();
        for handler in handlers {
            handler(id);
        }
    }
}

pub struct Rig {
    pub app: App,
    pub library: Library,
    pub player: Player,
    pub auth: Auth,
    pub cache: Cache,
    pub server: Server,
    pub picker: ScriptedPicker,
    pub notifier: Arc<TestNotifier>,
    _prefs: watch::Sender<Prefs>,
    pub dir: TempDir,
}

pub fn timing() -> Timing {
    Timing {
        sweep: Duration::from_secs(3600),
        recheck: Duration::from_secs(3600),
        sync_poll: Duration::from_secs(3600),
        sync_after_write: Duration::from_millis(20),
        probe: Duration::from_millis(20),
        probe_max: Duration::from_millis(40),
        create_refresh: vec![Duration::from_millis(60), Duration::from_millis(120)],
        order_debounce: Duration::from_millis(40),
        aura_debounce: Duration::from_millis(40),
        cover_look: Duration::from_millis(20),
        cover_look_max: Duration::from_millis(40),
        cover_budget: Duration::from_secs(3),
        delivery_probe: Duration::from_millis(20),
        ..Timing::default()
    }
}

pub async fn rig(script: Script) -> Rig {
    build(script, timing(), |_| {}, false).await
}

pub async fn rig_with(script: Script, timing: Timing, prepare: impl FnOnce(&Path)) -> Rig {
    build(script, timing, prepare, false).await
}

pub async fn rig_in(root: &Path, script: Script, timing: Timing) -> Rig {
    build_in(
        TempDir::new_in(root).unwrap(),
        script,
        timing,
        |_| {},
        false,
    )
    .await
}

pub async fn deck_rig(script: Script) -> Rig {
    build(script, timing(), |_| {}, true).await
}

async fn build(script: Script, timing: Timing, prepare: impl FnOnce(&Path), deck: bool) -> Rig {
    build_in(tempfile::tempdir().unwrap(), script, timing, prepare, deck).await
}

async fn build_in(
    dir: TempDir,
    script: Script,
    timing: Timing,
    prepare: impl FnOnce(&Path),
    deck: bool,
) -> Rig {
    prepare(&dir.path().join("data"));
    let script = script
        .on("/me", [ok(ME_JSON)])
        .fallback("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let server = script.serve().await;
    let files = script.files().await;
    let root = dir.path();
    let status = Server::closed().await;
    let net = net(root);
    let api = Api::new(net.clone(), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let picker = ScriptedPicker::default();
    let mut builder = app_builder_with(root, Arc::new(picker.clone()));
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, player_timing()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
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
    if deck {
        bind_deck(&mut builder, &player, &cache, &auth);
    }
    let notifier = Arc::new(TestNotifier::default());
    let library = sc_library::register(
        &mut builder,
        Deps {
            store,
            api,
            auth: auth.clone(),
            player: player.clone(),
            settings,
            cache: cache.clone(),
            timing,
            notifier: Some(notifier.clone()),
        },
    )
    .unwrap();
    Rig {
        app: builder.build(),
        library,
        player,
        auth,
        cache,
        server,
        dir,
        picker,
        notifier,
        _prefs: prefs,
    }
}

fn bind_deck(builder: &mut Builder, player: &Player, cache: &Cache, auth: &Auth) {
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    let pace = Pace {
        tick: Duration::from_millis(50),
        preload_delay: Duration::from_millis(50),
        copy_race: HANG,
        slow_load: HANG,
        seek_report: Duration::from_millis(150),
        stuck: None,
    };
    sc_player::bind(
        builder,
        player,
        Parts {
            engine,
            cache: cache.clone(),
            auth: auth.clone(),
            scrobbler: None,
            local: None,
            pace,
        },
    );
}

fn bases(base: &str) -> Bases {
    Bases {
        api: base.into(),
        api_star: base.into(),
        stream: base.into(),
        stream_star: base.into(),
        storage: base.into(),
        storage_star: base.into(),
    }
}

fn player_timing() -> sc_player::Timing {
    sc_player::Timing {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: Duration::from_secs(3600),
        resync: Duration::from_secs(1),
        taste_wait: HANG,
    }
}

impl Rig {
    pub async fn sign_in(&self) {
        self.auth.set_session("t").await.unwrap();
        let app = self.app.clone();
        settle("me entity", move || has(&app, &format!("user:{ME}"))).await;
        let server = &self.server;
        settle("boot loads", || server.count("/blocked-artists") > 0).await;
        quiet(30).await;
    }

    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app.dispatch(method, args).await.unwrap()
    }

    pub fn hits(&self, path: &str) -> usize {
        self.server.count(path)
    }

    pub fn writes(&self, method: &str, path: &str) -> usize {
        self.server
            .hits()
            .iter()
            .filter(|hit| hit.method == method && hit.path.split('?').next() == Some(path))
            .count()
    }

    pub fn items(&self, list: &str) -> Vec<String> {
        get(&self.app, &format!("list:{list}"))
            .map(|view| serde_json::from_value(view["items"].clone()).unwrap())
            .unwrap_or_default()
    }

    pub fn reaction(&self, urn: &str) -> Value {
        get(&self.app, &format!("reaction:{urn}")).unwrap_or(Value::Null)
    }

    pub fn offline_liked(&self) -> Vec<String> {
        get(&self.app, sc_cache::OFFLINE_KEY)
            .map(|view| serde_json::from_value(view["likedUrns"].clone()).unwrap())
            .unwrap_or_default()
    }

    pub async fn offline_track(&self, urn: &str) -> Option<Value> {
        let found = self
            .call("cache.offline_tracks", json!({ "urns": [urn] }))
            .await;
        found.as_array().and_then(|tracks| tracks.first().cloned())
    }

    pub fn track(&self, urn: &str) -> Value {
        get(&self.app, &format!("track:{urn}")).unwrap_or(Value::Null)
    }
}

pub fn ok(body: &str) -> Reply {
    Reply::json(200, body)
}

pub fn status(code: u16, error: &str) -> Reply {
    Reply::json(code, &json!({ "error": error, "code": error }).to_string())
}

pub fn track_json(id: i64) -> Value {
    json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": 180000,
        "playback_count": id * 10,
        "user": { "id": id, "urn": format!("soundcloud:users:{id}"), "username": format!("artist {id}") },
    })
}

pub fn playlist_urn(id: i64) -> String {
    format!("soundcloud:playlists:{id}")
}

pub fn playlist_json(id: i64) -> Value {
    json!({
        "id": id,
        "urn": playlist_urn(id),
        "title": format!("playlist {id}"),
        "track_count": 3,
        "user": { "id": 7, "urn": ME, "username": "loli" },
    })
}

pub fn comment_json(id: i64, timestamp: Option<u32>, body: &str) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:comments:{id}"),
        "body": body,
        "created_at": "2026-11-30T10:00:00Z",
        "timestamp": timestamp,
        "track_id": 1,
        "user": { "id": 9, "urn": "soundcloud:users:9", "username": "fan" },
    })
}

pub fn hit_body(rig: &Rig, method: &str, path: &str) -> Vec<Value> {
    rig.server
        .hits()
        .iter()
        .filter(|hit| hit.method == method && hit.path.split('?').next() == Some(path))
        .map(|hit| serde_json::from_str(&hit.body).unwrap_or(Value::Null))
        .collect()
}

pub async fn failing(rig: &Rig, method: &str, args: Value) -> String {
    rig.app.dispatch(method, args).await.unwrap_err().code
}

pub fn track(id: i64) -> Track {
    serde_json::from_value(track_json(id)).unwrap()
}

pub fn tracks(ids: impl IntoIterator<Item = i64>) -> Vec<Track> {
    ids.into_iter().map(track).collect()
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

pub fn encoded(urn: &str) -> String {
    urn.replace(':', "%3A")
}

pub fn page(ids: impl IntoIterator<Item = i64>, more: bool) -> Reply {
    paged(ids.into_iter().map(track_json).collect(), more, Value::Null)
}

pub fn paged(collection: Vec<Value>, more: bool, sync: Value) -> Reply {
    let mut body = json!({ "collection": collection, "has_more": more });
    if !sync.is_null() {
        body["sync"] = sync;
    }
    Reply::json(200, &body.to_string())
}

pub fn has(app: &App, key: &str) -> bool {
    app.store().get(key).is_some()
}

pub fn get(app: &App, key: &str) -> Option<Value> {
    app.store().get(key).map(|slice| Value::clone(&slice.value))
}

pub fn keys(app: &App, prefix: &str) -> Vec<String> {
    let mut keys: Vec<String> = app
        .snapshot(&[prefix.to_string()])
        .slices
        .iter()
        .map(|slice| slice.key.to_string())
        .collect();
    keys.sort();
    keys
}

pub fn notices(changes: &mut Receiver<Change>) -> Vec<Value> {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter_map(|change| match change {
            Change::Event(event) if &*event.name == "library.notice" => {
                Some(Value::clone(&event.payload))
            }
            _ => None,
        })
        .collect()
}

pub async fn settle(what: &str, check: impl Fn() -> bool) {
    for _ in 0..3000 {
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

pub async fn open(rig: &Rig, key: Value) -> String {
    let opened = rig.call("library.open", json!({ "key": key })).await;
    opened.as_str().unwrap().to_string()
}

pub async fn loaded(rig: &Rig, list: &str, count: usize) {
    let app = rig.app.clone();
    let key = format!("list:{list}");
    settle(&key.clone(), move || {
        get(&app, &key).is_some_and(|view| {
            view["fetching"] == false && view["items"].as_array().map(Vec::len) == Some(count)
        })
    })
    .await;
}

pub fn current(player: &Player) -> Option<i64> {
    player.current().map(|track| track.id)
}
