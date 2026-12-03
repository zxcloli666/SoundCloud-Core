#![allow(dead_code)]

pub mod fixtures;
pub mod handlers;
pub mod http;
pub mod queries;
pub mod room_ops;
pub mod server;

use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, Deps as CacheDeps, Prefs};
use sc_link::Link;
use sc_model::Track;
use sc_player::{DECK_KEY, Pace, Parts, Player, Timing as PlayerTiming};
use sc_rooms::clock::WallClock;
use sc_rooms::{Deps, Rooms, Timing};
use sc_store::Store;
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::watch;

use server::RoomsServer;

pub struct ClientRig {
    pub app: App,
    pub rooms: Rooms,
    pub player: Player,
    pub engine: Engine,
    pub auth: Auth,
    pub link: Link,
    pub clock: WallClock,
    pub cache: Cache,
    _prefs: watch::Sender<Prefs>,
    _dir: TempDir,
}

pub fn fast_timing() -> Timing {
    Timing {
        poll_timeout: Duration::from_secs(5),
        quick_timeout: Duration::from_secs(5),
        clock_warmup_samples: 2,
        clock_refresh: Duration::from_secs(3600),
        backoff_base: Duration::from_millis(20),
        backoff_max: Duration::from_millis(80),
        open_refresh: Duration::from_millis(80),
        barrier_timeout: Duration::from_secs(3),
        gate_timeout: Duration::from_secs(3),
        start_lead_ms: 80,
        heartbeat: Duration::from_secs(3600),
        host_drift_ms: 600.0,
        drift_check: Duration::from_millis(80),
        align_cooldown: Duration::from_millis(100),
        notice_cooldown: Duration::from_millis(100),
        handoff_banner: Duration::from_secs(5),
        tail_slack_sec: 4.0,
        tail_cut_ms: 50,
        profile_timeout: Duration::from_secs(30),
    }
}

pub async fn client(server: &RoomsServer, token: &str, clock: WallClock) -> ClientRig {
    client_with_timing(server, token, clock, fast_timing()).await
}

pub async fn client_with_timing(
    server: &RoomsServer,
    token: &str,
    clock: WallClock,
    timing: Timing,
) -> ClientRig {
    let dir = tempfile::tempdir().unwrap();
    let net = net(dir.path());
    let base = &server.base;
    let api = Api::new(net.clone(), endpoints(base, base, base));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let link = sc_link::register(&mut builder, &store, &api, &auth, None).unwrap();
    let player_timing = PlayerTiming {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: Duration::from_millis(50),
        resync: Duration::from_millis(100),
        taste_wait: Duration::from_secs(2),
    };
    let player = sc_player::register(&mut builder, &store, &api, player_timing).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        CacheDeps {
            net,
            api: api.clone(),
            auth: auth.clone(),
            store,
            bases: Bases {
                api: base.into(),
                api_star: base.into(),
                stream: base.into(),
                stream_star: base.into(),
                storage: base.into(),
                storage_star: base.into(),
            },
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
            scrobbler: None,
            local: None,
            pace: Pace {
                tick: Duration::from_millis(40),
                preload_delay: Duration::from_millis(40),
                copy_race: Duration::from_secs(60),
                slow_load: Duration::from_secs(60),
                seek_report: Duration::from_millis(150),
                stuck: None,
            },
        },
    );
    let mut deps = Deps::new(api, auth.clone(), player.clone(), settings);
    deps.timing = timing;
    deps.clock = clock.clone();
    let rooms = sc_rooms::register(&mut builder, deps);
    let app = builder.build();

    if !token.is_empty() {
        auth.set_session(token).await.unwrap();
        until("profile loaded", || auth.session().user.is_some()).await;
    }

    ClientRig {
        app,
        rooms,
        player,
        engine,
        auth,
        link,
        clock,
        cache,
        _prefs: prefs,
        _dir: dir,
    }
}

impl ClientRig {
    pub fn slice(&self, key: &str) -> Value {
        let snapshot = self.app.snapshot(&[key.to_owned()]);
        snapshot
            .slices
            .first()
            .map(|s| Value::clone(&s.value))
            .unwrap_or(Value::Null)
    }

    pub fn slice_version(&self, key: &str) -> u64 {
        let snapshot = self.app.snapshot(&[key.to_owned()]);
        snapshot.slices.first().map_or(0, |s| s.version)
    }

    pub fn playing_file(&self, id: i64) -> bool {
        let deck = self.slice(DECK_KEY);
        deck["file"] == format!("soundcloud:tracks:{id}") && deck["loading"] == false
    }
}

pub fn track(id: i64, seconds: f32) -> Track {
    serde_json::from_value(fixtures::track_json(id, seconds)).unwrap()
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..400 {
        if done() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    panic!("timed out waiting for {what}");
}
