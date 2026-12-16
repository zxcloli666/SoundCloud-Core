use std::sync::Arc;
use std::time::{Duration, Instant};

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_app::App;
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_cache::{Bases, Cache, Deps, Prefs};
use sc_model::Track;
use sc_player::{Pace, Parts, Player, Timing};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::watch;

pub use crate::audio::{RATE, STEP, drain, join_wav, measure_rms, wait_rms, wav};

pub fn track(id: i64, duration_ms: u32) -> Track {
    song(id, &format!("track {id}"), "artist", duration_ms)
}

pub fn song(id: i64, title: &str, artist: &str, duration_ms: u32) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": title,
        "duration": duration_ms,
        "user": { "id": id, "urn": format!("soundcloud:users:{id}"), "username": artist },
    }))
    .unwrap()
}

pub struct HttpReply {
    pub status: u16,
    pub content_type: &'static str,
    pub location: Option<String>,
    pub body: Vec<u8>,
    pub stall: Option<watch::Receiver<bool>>,
}

impl HttpReply {
    pub fn ok_json(body: Vec<u8>) -> Self {
        Self {
            status: 200,
            content_type: "application/json",
            location: None,
            body,
            stall: None,
        }
    }

    pub fn not_found() -> Self {
        Self {
            status: 404,
            ..Self::ok_json(b"{}".to_vec())
        }
    }

    pub fn redirect(location: String) -> Self {
        Self {
            status: 302,
            location: Some(location),
            ..Self::ok_json(b"{}".to_vec())
        }
    }

    pub fn wav(body: Vec<u8>) -> Self {
        Self {
            content_type: "audio/wav",
            ..Self::ok_json(body)
        }
    }
}

pub struct HttpServer {
    pub base: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for HttpServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn start_server(
    handler: impl Fn(&str, &str, &str, &str) -> HttpReply + Send + Sync + 'static,
) -> HttpServer {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let handler = Arc::new(handler);
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buf = vec![0u8; 8192];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let raw = String::from_utf8_lossy(&buf[..n]);
                let mut first = raw.lines().next().unwrap_or("").split_whitespace();
                let method = first.next().unwrap_or("GET");
                let target = first.next().unwrap_or("/");
                let (path, query) = target.split_once('?').unwrap_or((target, ""));
                let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
                let reply = handler(method, path, query, body);
                if let Some(mut stall) = reply.stall {
                    let _ = stall.wait_for(|open| *open).await;
                }
                let mut head = format!(
                    "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.content_type,
                    reply.body.len()
                );
                if let Some(loc) = reply.location {
                    head.push_str(&format!("Location: {loc}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&reply.body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    HttpServer { base, task }
}

pub struct ParityRig {
    pub app: App,
    pub player: Player,
    pub auth: Auth,
    pub cache: Cache,
    pub engine: Engine,
    _servers: Vec<HttpServer>,
    _prefs: watch::Sender<Prefs>,
    _dir: TempDir,
}

pub async fn build_rig(
    api_server: HttpServer,
    star_server: Option<HttpServer>,
    stepping: bool,
    copy_race: Duration,
) -> ParityRig {
    let dir = tempfile::tempdir().unwrap();
    let net_handle = net(dir.path());
    let api_base = api_server.base.clone();
    let star_base = star_server
        .as_ref()
        .map_or_else(|| api_base.clone(), |s| s.base.clone());
    let api = Api::new(
        net_handle.clone(),
        endpoints(&api_base, &api_base, &api_base),
    );
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        Deps {
            net: net_handle,
            api,
            auth: auth.clone(),
            store,
            bases: Bases {
                api: api_base.clone(),
                api_star: star_base.clone(),
                stream: api_base.clone(),
                stream_star: star_base.clone(),
                storage: api_base,
                storage_star: star_base,
            },
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: player.playing(),
        },
    )
    .unwrap();
    let engine = if stepping {
        Engine::start_stepping(EngineConfig::default(), STEP, None)
    } else {
        Engine::start(EngineConfig {
            cache_dir: None,
            silent: true,
        })
    };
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
                copy_race,
                slow_load: Duration::from_secs(60),
                seek_report: Duration::from_millis(150),
                stuck: None,
            },
        },
    );
    let mut servers = vec![api_server];
    if let Some(s) = star_server {
        servers.push(s);
    }
    ParityRig {
        app: builder.build(),
        player,
        auth,
        cache,
        engine,
        _servers: servers,
        _prefs: prefs,
        _dir: dir,
    }
}

pub fn slice(app: &App, key: &str) -> Value {
    app.snapshot(&[key.to_string()])
        .slices
        .first()
        .map(|s| (*s.value).clone())
        .unwrap_or(Value::Null)
}

pub async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(15);
    while !done() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
}
