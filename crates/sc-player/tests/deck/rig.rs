use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::{App, Change};
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, CacheWeak, Deps, Prefs};
use sc_model::Track;
use sc_player::{DECK_KEY, LocalFiles, NOTICE_EVENT, Pace, Parts, Player, Timing};
use sc_scrobble::{Endpoints, ScrobbleConfig, Scrobbler};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::watch;
use tokio::time::Instant;

use crate::answers::answer;
pub use crate::answers::{Shelf, shelf};
use crate::server::Server;

const PATIENCE: Duration = Duration::from_secs(60);

struct Stop(CacheWeak);

impl Drop for Stop {
    fn drop(&mut self) {
        if let Ok(handle) = Handle::try_current()
            && handle.runtime_flavor() == RuntimeFlavor::MultiThread
        {
            tokio::task::block_in_place(|| {
                handle.block_on(async {
                    let deadline = Instant::now() + Duration::from_secs(2);
                    while self.0.upgrade().is_some() && Instant::now() < deadline {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                });
            });
        }
    }
}

pub struct Rig {
    pub app: App,
    pub player: Player,
    pub cache: Cache,
    pub auth: Auth,
    pub engine: Engine,
    pub scrobbler: Scrobbler,
    pub server: Server,
    pub prefs: watch::Sender<Prefs>,
    pub shelf: Arc<Mutex<Shelf>>,
    _stop: Stop,
    dir: TempDir,
}

pub async fn rig(shelf: Shelf) -> Rig {
    rig_with(shelf, None).await
}

pub async fn rig_with(shelf: Shelf, local: Option<Arc<dyn LocalFiles>>) -> Rig {
    build(shelf, local, tempfile::tempdir().unwrap(), &[]).await
}

pub async fn rig_outputs(shelf: Shelf, outputs: &[&str]) -> Rig {
    build(shelf, None, tempfile::tempdir().unwrap(), outputs).await
}

async fn build(
    shelf: Shelf,
    local: Option<Arc<dyn LocalFiles>>,
    dir: TempDir,
    outputs: &[&str],
) -> Rig {
    let rows = Arc::new(AtomicU64::new(0));
    let stuck_after = shelf.stuck_after;
    let top_up_delay = shelf.top_up_delay;
    let short_track_min_ms = shelf.short_track_min_ms;
    let shelf = Arc::new(Mutex::new(shelf));
    let served = shelf.clone();
    let server = Server::start(move |hit| answer(&served.lock().unwrap(), &rows, hit)).await;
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
    player.set_telemetry_timing(
        short_track_min_ms.unwrap_or(5_000),
        Duration::from_millis(50),
    );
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
    if !outputs.is_empty() {
        engine.simulate_outputs(outputs);
    }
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
    let stop = Stop(cache.downgrade());
    Rig {
        app: builder.build(),
        player,
        cache,
        auth,
        engine,
        scrobbler,
        server,
        prefs,
        shelf,
        _stop: stop,
        dir,
    }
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
    pub async fn reopen(self, outputs: &[&str]) -> Rig {
        let shelf = std::mem::take(&mut *self.shelf.lock().unwrap());
        let dir = self.dir;
        build(shelf, None, dir, outputs).await
    }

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
        let wait = tokio::time::timeout(PATIENCE, async {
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
    let deadline = Instant::now() + PATIENCE;
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}
