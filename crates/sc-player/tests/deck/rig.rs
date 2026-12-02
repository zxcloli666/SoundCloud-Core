use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::{App, Change};
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, Deps, Prefs};
use sc_model::Track;
use sc_player::{DECK_KEY, LocalFiles, NOTICE_EVENT, Pace, Parts, Player, Timing};
use sc_scrobble::{Endpoints, ScrobbleConfig, Scrobbler};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{Semaphore, watch};

use crate::server::{Hit, Reply, Server, Trickle};

const USER: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;

#[derive(Default)]
pub struct Shelf {
    pub seconds: HashMap<i64, f32>,
    pub stalled: HashSet<i64>,
    pub trickled: HashMap<i64, Trickle>,
    pub broken: HashSet<i64>,
    pub fresh: HashMap<i64, Value>,
    pub fresh_gate: Option<Arc<Semaphore>>,
    pub resolved: Option<Value>,
    pub playback: Option<&'static str>,
    pub stuck_after: Option<Duration>,
    pub top_up_delay: Option<Duration>,
    pub related: Option<Value>,
}

pub struct Rig {
    pub app: App,
    pub player: Player,
    pub cache: Cache,
    pub auth: Auth,
    pub engine: Engine,
    pub scrobbler: Scrobbler,
    pub server: Server,
    _dir: TempDir,
    _prefs: watch::Sender<Prefs>,
}

pub async fn rig(shelf: Shelf) -> Rig {
    rig_with(shelf, None).await
}

pub async fn rig_with(shelf: Shelf, local: Option<Arc<dyn LocalFiles>>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let rows = Arc::new(AtomicU64::new(0));
    let stuck_after = shelf.stuck_after;
    let top_up_delay = shelf.top_up_delay;
    let shelf = Arc::new(Mutex::new(shelf));
    let server = Server::start(move |hit| answer(&shelf.lock().unwrap(), &rows, hit)).await;
    let net = net(dir.path());
    let base = &server.base;
    let api = Api::new(net.clone(), endpoints(base, base, base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let scrobbler = sc_scrobble::register(
        &mut builder,
        net.clone(),
        &store,
        ScrobbleConfig {
            lastfm: None,
            endpoints: Endpoints {
                listenbrainz_api: format!("{}/1", server.base),
                listenbrainz_site: format!("{}/user", server.base),
                ..Endpoints::default()
            },
            timing: Default::default(),
        },
    )
    .unwrap();
    let mut player_timing = timing();
    if let Some(delay) = top_up_delay {
        player_timing.top_up_delay = delay;
    }
    let player = sc_player::register(&mut builder, &store, &api, player_timing).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        Deps {
            net,
            api,
            auth: auth.clone(),
            store,
            bases: bases(&server.base),
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: player.playing(),
        },
    )
    .unwrap();
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    sc_player::bind(
        &mut builder,
        &player,
        Parts {
            engine: engine.clone(),
            cache: cache.clone(),
            auth: auth.clone(),
            scrobbler: Some(scrobbler.clone()),
            local,
            pace: pace(stuck_after),
        },
    );
    Rig {
        app: builder.build(),
        player,
        cache,
        auth,
        engine,
        scrobbler,
        server,
        _dir: dir,
        _prefs: prefs,
    }
}

fn answer(shelf: &Shelf, rows: &AtomicU64, hit: &Hit) -> Reply {
    let path = hit.path.split('?').next().unwrap_or_default();
    if let Some(rest) = path.strip_prefix("/tracks/")
        && rest.ends_with("/stream")
    {
        return Reply::redirect(&format!("/audio/{}", id_in(rest)));
    }
    if let Some(rest) = path.strip_prefix("/tracks/")
        && rest.ends_with("/related")
    {
        return match &shelf.related {
            Some(body) => Reply::json(200, &body.to_string()),
            None => Reply::json(200, r#"{"collection":[]}"#),
        };
    }
    if let Some(rest) = path.strip_prefix("/tracks/")
        && hit.method == "GET"
    {
        let id: i64 = id_in(rest).parse().unwrap_or_default();
        let Some(fresh) = shelf.fresh.get(&id) else {
            return Reply::json(404, "{}");
        };
        let reply = Reply::json(200, &fresh.to_string());
        return match &shelf.fresh_gate {
            Some(gate) => reply.held(gate),
            None => reply,
        };
    }
    if let Some(id) = path.strip_prefix("/audio/") {
        let id: i64 = id.parse().unwrap_or_default();
        if shelf.broken.contains(&id) {
            return Reply::garbage();
        }
        let reply = Reply::audio(shelf.seconds.get(&id).copied().unwrap_or(3.0));
        if shelf.stalled.contains(&id) {
            return reply.after(Duration::from_secs(60));
        }
        if let Some(trickle) = shelf.trickled.get(&id) {
            return reply.trickled(*trickle);
        }
        return reply;
    }
    match (hit.method.as_str(), path) {
        ("POST", "/history") => {
            let row = rows.fetch_add(1, Ordering::SeqCst) + 1;
            Reply::json(200, &json!({ "id": format!("h{row}") }).to_string())
        }
        ("GET", "/me") => Reply::json(200, USER),
        ("GET", "/resolve") => match &shelf.resolved {
            Some(resolved) => Reply::json(200, &resolved.to_string()),
            None => Reply::json(404, "{}"),
        },
        ("GET", "/verdict") => match shelf.playback {
            Some(role) => Reply::json(
                200,
                &json!({ "roles": { "main": "operational", "playback": role } }).to_string(),
            ),
            None => Reply::json(404, "{}"),
        },
        ("GET", "/tracks") => Reply::json(200, r#"{"collection":[]}"#),
        (_, "/1/validate-token") => Reply::json(200, r#"{"valid":true,"user_name":"u"}"#),
        (_, "/1/submit-listens") => Reply::json(200, r#"{"status":"ok"}"#),
        ("POST", "/events") => Reply::json(200, "{}"),
        ("POST", listened) if listened.starts_with("/history/") => Reply::json(200, "{}"),
        _ => Reply::json(404, "{}"),
    }
}

fn id_in(segment: &str) -> String {
    let encoded = segment.trim_end_matches("/stream");
    let digits: String = encoded
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.chars().rev().collect()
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

fn timing() -> Timing {
    Timing {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: Duration::from_secs(3600),
        resync: Duration::from_millis(200),
        taste_wait: Duration::from_secs(2),
    }
}

fn pace(stuck: Option<Duration>) -> Pace {
    Pace {
        tick: Duration::from_millis(50),
        preload_delay: Duration::from_millis(50),
        copy_race: Duration::from_secs(60),
        slow_load: Duration::from_secs(60),
        seek_report: Duration::from_millis(150),
        stuck,
    }
}

pub fn shelf(tracks: &[(i64, f32)]) -> Shelf {
    Shelf {
        seconds: tracks.iter().copied().collect(),
        ..Shelf::default()
    }
}

pub fn track(id: i64, seconds: f32) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": (seconds * 1000.0) as u32,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

impl Rig {
    pub fn play(&self, tracks: &[Track]) {
        self.player
            .play(tracks[0].clone(), Some(tracks.to_vec()), None);
    }

    pub async fn sign_in(&self) {
        self.auth.set_session("token").await.unwrap();
        until("the user loads", || self.auth.session().user.is_some()).await;
    }

    pub async fn settings(&self, patch: Value) {
        self.app.dispatch("settings.patch", patch).await.unwrap();
    }

    pub fn slice(&self, key: &str) -> Value {
        let snapshot = self.app.snapshot(&[key.to_string()]);
        snapshot
            .slices
            .first()
            .map(|slice| Value::clone(&slice.value))
            .unwrap_or(Value::Null)
    }

    pub fn deck(&self) -> Value {
        self.slice(DECK_KEY)
    }

    pub fn playing_file(&self, id: i64) -> bool {
        let deck = self.deck();
        deck["file"] == urn(id) && deck["loading"] == false
    }

    pub fn current(&self) -> Option<i64> {
        self.player.current().map(|track| track.id)
    }

    pub fn events(&self, kind: &str) -> Vec<Value> {
        self.server
            .bodies("POST", "/events")
            .into_iter()
            .filter(|body| body["eventType"] == kind)
            .collect()
    }

    pub fn notices(&self) -> Notices {
        Notices(self.app.store().bus().subscribe())
    }
}

pub struct Notices(Receiver<Change>);

impl Notices {
    pub async fn next(&mut self) -> Value {
        let wait = tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                match self.0.recv().await {
                    Ok(Change::Event(event)) if &*event.name == NOTICE_EVENT => {
                        return Value::clone(&event.payload);
                    }
                    Err(RecvError::Closed) => panic!("the app bus closed"),
                    _ => {}
                }
            }
        });
        wait.await.expect("no player notice came")
    }
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..500 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("timed out waiting for {what}");
}
