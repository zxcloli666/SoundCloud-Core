#![allow(dead_code)]

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};
use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints};
use sc_app::{App, Change};
use sc_model::Track;
use sc_net::wreq::{Proxy, Uri};
use sc_net::{Net, NetConfig, SystemProxy};
use sc_palette::{CURRENT_KEY, Deps, Palette, Rgb};
use sc_player::Player;
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::broadcast::Receiver;
use tokio::sync::{Notify, watch};

struct DirectOnly;

impl SystemProxy for DirectOnly {
    fn proxy_for(&self, _uri: &Uri) -> Option<Proxy> {
        None
    }
}

#[derive(Clone)]
pub struct Latch(Arc<watch::Sender<bool>>);

impl Latch {
    pub fn new() -> Self {
        Self(Arc::new(watch::Sender::new(false)))
    }

    pub fn open(&self) {
        self.0.send_replace(true);
    }

    pub async fn wait(&self) {
        let mut rx = self.0.subscribe();
        let _ = rx.wait_for(|done| *done).await;
    }
}

#[derive(Clone)]
struct Reply {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
    gate: Option<Latch>,
    done: Option<Latch>,
}

#[derive(Clone)]
pub struct ImageServer {
    pub base: String,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
    hits: Arc<Mutex<Vec<String>>>,
    hit_notify: Arc<Notify>,
}

impl ImageServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Reply>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let hit_notify = Arc::new(Notify::new());
        let r = routes.clone();
        let h = hits.clone();
        let n = hit_notify.clone();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let routes = r.clone();
                let hits = h.clone();
                let notify = n.clone();
                tokio::spawn(async move {
                    let mut raw = Vec::new();
                    let mut buf = [0u8; 4096];
                    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                        let read = socket.read(&mut buf).await.unwrap_or(0);
                        if read == 0 {
                            return;
                        }
                        raw.extend_from_slice(&buf[..read]);
                    }
                    let head = String::from_utf8_lossy(&raw);
                    let target = head
                        .lines()
                        .find_map(|line| {
                            let (name, value) = line.split_once(':')?;
                            name.eq_ignore_ascii_case("x-target")
                                .then(|| value.trim().to_owned())
                        })
                        .and_then(|encoded| BASE64.decode(encoded).ok())
                        .and_then(|bytes| String::from_utf8(bytes).ok())
                        .unwrap_or_default();
                    hits.lock().unwrap().push(target.clone());
                    notify.notify_waiters();
                    let reply = routes
                        .lock()
                        .unwrap()
                        .get(&target)
                        .cloned()
                        .unwrap_or(Reply {
                            status: 404,
                            content_type: "text/plain",
                            body: b"missing".to_vec(),
                            gate: None,
                            done: None,
                        });
                    if let Some(gate) = &reply.gate {
                        gate.wait().await;
                    }
                    let resp = format!(
                        "HTTP/1.1 {} X\r\ncontent-type: {}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        reply.status,
                        reply.content_type,
                        reply.body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.write_all(&reply.body).await;
                    let _ = socket.shutdown().await;
                    if let Some(done) = &reply.done {
                        done.open();
                    }
                });
            }
        });
        Self {
            base,
            routes,
            hits,
            hit_notify,
        }
    }

    pub fn mount(&self, url: &str, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status: 200,
                content_type: "image/png",
                body,
                gate: None,
                done: None,
            },
        );
    }

    pub fn mount_gated(&self, url: &str, body: Vec<u8>, gate: Latch, done: Latch) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status: 200,
                content_type: "image/png",
                body,
                gate: Some(gate),
                done: Some(done),
            },
        );
    }

    pub fn mount_bad(&self, url: &str, status: u16, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status,
                content_type: "image/png",
                body,
                gate: None,
                done: None,
            },
        );
    }

    pub fn count(&self, url: &str) -> usize {
        self.hits
            .lock()
            .unwrap()
            .iter()
            .filter(|hit| hit.as_str() == url)
            .count()
    }

    pub async fn wait_hit(&self, url: &str) {
        let wait = async {
            loop {
                let notified = self.hit_notify.notified();
                if self.count(url) > 0 {
                    return;
                }
                notified.await;
            }
        };
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .unwrap();
    }
}

pub fn png(rgb: Rgb) -> Vec<u8> {
    let mut img = RgbaImage::new(64, 64);
    for px in img.pixels_mut() {
        *px = Rgba([rgb[0], rgb[1], rgb[2], 255]);
    }
    let mut buf = Vec::new();
    DynamicImage::ImageRgba8(img)
        .write_to(&mut Cursor::new(&mut buf), ImageFormat::Png)
        .unwrap();
    buf
}

pub fn track(id: i64, artwork_url: Option<&str>, avatar_url: Option<&str>) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": 180000,
        "artwork_url": artwork_url,
        "user": {
            "id": 1,
            "urn": "soundcloud:users:1",
            "username": "artist",
            "avatar_url": avatar_url,
        },
    }))
    .unwrap()
}

pub struct Rig {
    pub app: App,
    pub player: Player,
    pub palette: Palette,
    pub images: ImageServer,
    _dir: TempDir,
}

pub async fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let images = ImageServer::start().await;
    let status = Server::closed().await;
    let mut config = NetConfig::new(root.join("data"), root.join("cache"));
    config.system_proxy = Some(Arc::new(DirectOnly));
    config.images_upstream = images.base.clone();
    let net = Net::new(config).unwrap();
    let api = Api::new(net.clone(), endpoints(&status, &status, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(root);
    sc_settings::register(&mut builder, &store, None).unwrap();
    let player = sc_player::register(
        &mut builder,
        &store,
        &api,
        sc_player::Timing {
            source_retries: vec![Duration::from_millis(10)],
            top_up_delay: Duration::from_secs(600),
            resync: Duration::from_secs(1),
            taste_wait: Duration::from_secs(600),
        },
    )
    .unwrap();
    let palette = sc_palette::register(
        &mut builder,
        Deps {
            net: net.clone(),
            player: player.clone(),
        },
    );
    Rig {
        app: builder.build(),
        player,
        palette,
        images,
        _dir: dir,
    }
}

impl Rig {
    pub fn slice(&self) -> Value {
        Value::clone(&self.app.store().get(CURRENT_KEY).unwrap().value)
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
            match tokio::time::timeout(Duration::from_secs(10), changes.recv()).await {
                Ok(_) => {}
                Err(_) => panic!("never settled: {what}, slice={}", self.slice()),
            }
        }
    }
}
