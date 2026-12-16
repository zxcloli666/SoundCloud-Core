#![allow(dead_code)]

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use sc_app::{App, Config, Family, NoPicker, Opener, PortError, Ports, Window};
use sc_model::Track;
use sc_net::wreq::{Proxy, Uri};
use sc_net::{Net, NetConfig, SystemProxy};
use sc_waveform::{METHOD_BARS, WaveformBars};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::{Notify, watch};

struct DirectOnly;

impl SystemProxy for DirectOnly {
    fn proxy_for(&self, _uri: &Uri) -> Option<Proxy> {
        None
    }
}

struct NoWindow;

impl Window for NoWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

struct NoOpener;

impl Opener for NoOpener {
    fn open_url(&self, _: &str) -> Result<(), PortError> {
        Ok(())
    }
    fn reveal_path(&self, _: &Path) -> Result<(), PortError> {
        Ok(())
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
    body: Vec<u8>,
    gate: Option<Latch>,
}

#[derive(Clone)]
pub struct WaveServer {
    pub base: String,
    routes: Arc<Mutex<HashMap<String, Reply>>>,
    hits: Arc<Mutex<Vec<String>>>,
    notify: Arc<Notify>,
}

impl WaveServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let routes: Arc<Mutex<HashMap<String, Reply>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let notify = Arc::new(Notify::new());
        let r = routes.clone();
        let h = hits.clone();
        let n = notify.clone();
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
                            body: b"not found".to_vec(),
                            gate: None,
                        });
                    if let Some(gate) = &reply.gate {
                        gate.wait().await;
                    }
                    let resp = format!(
                        "HTTP/1.1 {} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                        reply.status,
                        reply.body.len()
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.write_all(&reply.body).await;
                    let _ = socket.shutdown().await;
                });
            }
        });
        Self {
            base,
            routes,
            hits,
            notify,
        }
    }

    pub fn mount(&self, url: &str, status: u16, body: Value) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status,
                body: body.to_string().into_bytes(),
                gate: None,
            },
        );
    }

    pub fn mount_raw(&self, url: &str, status: u16, body: Vec<u8>) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status,
                body,
                gate: None,
            },
        );
    }

    pub fn mount_gated(&self, url: &str, body: Value, gate: Latch) {
        self.routes.lock().unwrap().insert(
            url.to_owned(),
            Reply {
                status: 200,
                body: body.to_string().into_bytes(),
                gate: Some(gate),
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
                let notified = self.notify.notified();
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

pub struct Rig {
    pub app: App,
    pub net: Net,
    pub tracks: Family<Track>,
    pub server: WaveServer,
    _dir: TempDir,
}

pub async fn rig() -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let server = WaveServer::start().await;
    let mut config = NetConfig::new(root.join("data"), root.join("cache"));
    config.system_proxy = Some(Arc::new(DirectOnly));
    config.images_upstream = server.base.clone();
    let net = Net::new(config).unwrap();
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: Arc::new(NoOpener),
        picker: Arc::new(NoPicker),
    };
    let mut builder = App::builder(
        Config {
            version: "1.0.0".into(),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
        },
        Handle::current(),
        ports,
    );
    let tracks = builder.family::<Track>("track:");
    sc_waveform::register(&mut builder, net.clone());
    Rig {
        app: builder.build(),
        net,
        tracks,
        server,
        _dir: dir,
    }
}

pub fn track(id: i64, waveform_url: Option<&str>) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("track {id}"),
        "duration": 100_000,
        "waveform_url": waveform_url,
        "user": {
            "id": 1,
            "urn": "soundcloud:users:1",
            "username": "artist",
        },
    }))
    .unwrap()
}

pub fn wave_json(samples: &[f32]) -> Value {
    json!({
        "width": samples.len(),
        "height": 140,
        "samples": samples,
    })
}

pub async fn call_bars(app: &App, args: Value) -> Option<WaveformBars> {
    let value = app.dispatch(METHOD_BARS, args).await.unwrap();
    serde_json::from_value(value).unwrap()
}
