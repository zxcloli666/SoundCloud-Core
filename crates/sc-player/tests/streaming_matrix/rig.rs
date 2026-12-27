use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, CacheWeak, Decryptor, Deps, Prefs, Roots, StreamMode};
use sc_model::Track;
use sc_player::{DECK_KEY, Pace, Parts, Player, Timing};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::{Handle, RuntimeFlavor};
use tokio::sync::watch;

use crate::server::{Hit, Reply};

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

pub struct MatrixRig {
    pub app: App,
    pub player: Player,
    pub cache: Cache,
    pub auth: Auth,
    pub engine: Engine,
    incoming: PathBuf,
    _prefs: watch::Sender<Prefs>,
    _stop: Stop,
    _dir: TempDir,
}

impl MatrixRig {
    pub async fn start(bases: Bases, decryptor: Option<Arc<dyn Decryptor>>, premium: bool) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let net = net(dir.path());
        let api = Api::new(net.clone(), endpoints(&bases.api, &bases.api, &bases.api));
        let store = Store::new(dir.path().join("state"), Handle::current())
            .with_throttle(Duration::from_millis(20));
        let mut builder = app_builder(dir.path());
        sc_settings::register(&mut builder, &store, None).unwrap();
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
        let (prefs, prefs_rx) = watch::channel(Prefs {
            stream_mode: StreamMode::Hq,
            ..Prefs::default()
        });
        let roots = Roots::under(&dir.path().join("cache"));
        let incoming = roots.incoming.clone();
        let cache = sc_cache::register(
            &mut builder,
            Deps {
                net,
                api,
                auth: auth.clone(),
                store,
                bases,
                roots: Some(roots),
                transcoder: None,
                decryptor,
                prefs: prefs_rx,
                playing: player.playing(),
            },
        )
        .unwrap();
        let engine = Engine::start(EngineConfig {
            cache_dir: Some(dir.path().join("audio-normalization")),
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
                    preload_delay: Duration::from_secs(3600),
                    copy_race: Duration::from_secs(60),
                    slow_load: Duration::from_secs(60),
                    seek_report: Duration::from_millis(200),
                    stuck: None,
                },
            },
        );
        let stop = Stop(cache.downgrade());
        let app = builder.build();
        let rig = Self {
            app,
            player,
            cache,
            auth,
            engine,
            incoming,
            _prefs: prefs,
            _stop: stop,
            _dir: dir,
        };
        if premium {
            rig.auth.set_session("star-token").await.unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            while !rig.auth.premium() && Instant::now() < deadline {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert!(rig.auth.premium(), "premium session did not activate");
        }
        rig
    }

    pub fn slice(&self, key: &str) -> Value {
        self.app
            .snapshot(&[key.to_string()])
            .slices
            .first()
            .map(|slice| Value::clone(&slice.value))
            .unwrap_or(Value::Null)
    }

    pub fn playing_file(&self, id: i64) -> bool {
        let deck = self.slice(DECK_KEY);
        deck["file"] == urn(id) && deck["loading"] == false && self.engine.is_playing()
    }

    pub async fn wait_playing(&self, id: i64, started: Instant, timeout: Duration) -> Duration {
        let deadline = Instant::now() + timeout;
        while !self.playing_file(id) {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for track {id} to start playing (deck={:?})",
                self.slice(DECK_KEY)
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        started.elapsed()
    }

    pub async fn wait_cached(
        &self,
        id: i64,
        started: Instant,
        timeout: Duration,
    ) -> (Duration, PathBuf) {
        let target = urn(id);
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(entry) = self.cache.get_cache_entry(&target) {
                return (started.elapsed(), PathBuf::from(entry.path));
            }
            assert!(
                Instant::now() < deadline,
                "timed out waiting for track {id} to commit to cache"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }

    pub fn part_files(&self) -> Vec<String> {
        std::fs::read_dir(&self.incoming)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".part"))
            .collect()
    }

    pub fn now_quality(&self) -> Option<String> {
        self.slice("player.now")["quality"]
            .as_str()
            .map(ToOwned::to_owned)
    }

    pub fn now_source(&self) -> Option<String> {
        self.slice("player.now")["source"]
            .as_str()
            .map(ToOwned::to_owned)
    }
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

pub fn track(id: i64, secs: f64, storage_quality: Option<&str>) -> Track {
    let mut val = json!({
        "id": id,
        "urn": urn(id),
        "title": format!("matrix track {id}"),
        "duration": (secs * 1000.0) as u64,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "matrix" },
    });
    if let Some(q) = storage_quality {
        val["_scd_meta"] = json!({
            "storage_state": "ok",
            "storage_quality": q,
            "index_state": "done",
            "enrich_state": "done",
        });
    }
    serde_json::from_value(val).unwrap()
}

pub fn same_bases(base: &str) -> Bases {
    Bases {
        api: base.into(),
        api_star: base.into(),
        stream: base.into(),
        stream_star: base.into(),
        storage: base.into(),
        storage_star: base.into(),
    }
}

pub fn auth_reply(hit: &Hit) -> Option<Reply> {
    let path = hit.path.split('?').next().unwrap_or("");
    match path {
        "/me" => Some(Reply::json(
            200,
            r#"{"id":7,"urn":"soundcloud:users:7","username":"matrix"}"#,
        )),
        "/me/subscription" => Some(Reply::json(200, r#"{"premium":true}"#)),
        _ => None,
    }
}

pub fn print_metric(case: &str, size_bytes: usize, ttfa: Duration, full: Duration, detail: &str) {
    eprintln!(
        "[MATRIX] {case:<36} | size={:>6} KiB | ttfa={:>6} ms | full={:>6} ms | {detail}",
        size_bytes / 1024,
        ttfa.as_millis(),
        full.as_millis(),
    );
}
