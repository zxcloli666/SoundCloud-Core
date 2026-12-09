use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{app_builder, endpoints};
use sc_app::{App, Scope};
use sc_cache::{Bases, Cache, Deps, Prefs, Roots, register};
use sc_net::{Net, NetConfig};
use sc_rpc::ServerMsg;
use sc_store::Store;
use serde_json::Value;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::runtime::Handle;
use tokio::sync::watch;

pub struct Harness {
    pub app: App,
    pub cache: Cache,
    pub roots: Roots,
    _prefs: watch::Sender<Prefs>,
    _playing: watch::Sender<Option<String>>,
    pub dir: TempDir,
}

pub fn build(base: &str) -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let mut net_config = NetConfig::new(dir.path().join("data"), dir.path().join("cache"));
    net_config.images_upstream = base.to_string();
    let net_handle = Net::new(net_config).unwrap();
    let api = Api::new(net_handle.clone(), endpoints(base, base, base));
    let store = Store::new(dir.path().join("state"), Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let roots = Roots::under(&dir.path().join("audio-root"));
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let (playing, playing_rx) = watch::channel(None);
    let cache = register(
        &mut builder,
        Deps {
            net: net_handle,
            api,
            auth,
            store,
            bases: Bases {
                api: base.into(),
                api_star: base.into(),
                stream: base.into(),
                stream_star: base.into(),
                storage: base.into(),
                storage_star: base.into(),
            },
            roots: Some(roots.clone()),
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: playing_rx,
        },
    )
    .unwrap();
    Harness {
        app: builder.build(),
        cache,
        roots,
        _prefs: prefs,
        _playing: playing,
        dir,
    }
}

pub struct RawReply {
    pub status: u16,
    pub content_type: &'static str,
    pub extra_headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    pub gate: Option<watch::Receiver<bool>>,
}

pub struct RawServer {
    pub base: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for RawServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub async fn start_raw(
    handler: impl Fn(&str, &str) -> RawReply + Send + Sync + 'static,
) -> RawServer {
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
                let mut buf = vec![0u8; 4096];
                let Ok(n) = stream.read(&mut buf).await else {
                    return;
                };
                if n == 0 {
                    return;
                }
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|line| line.split_whitespace().nth(1))
                    .unwrap_or("/");
                let reply = handler(path, &req);
                if let Some(mut gate) = reply.gate {
                    let _ = gate.wait_for(|open| *open).await;
                }
                let mut head = format!(
                    "HTTP/1.1 {} OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
                    reply.status,
                    reply.content_type,
                    reply.body.len()
                );
                for (name, value) in reply.extra_headers {
                    head.push_str(&format!("{name}: {value}\r\n"));
                }
                head.push_str("\r\n");
                let _ = stream.write_all(head.as_bytes()).await;
                let _ = stream.write_all(&reply.body).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    RawServer { base, task }
}

pub fn slice(app: &App, key: &str) -> Value {
    let snap = app.snapshot(&[key.to_string()]);
    snap.slices
        .iter()
        .find(|s| &*s.key == key)
        .map(|s| (*s.value).clone())
        .unwrap_or(Value::Null)
}

pub async fn wait_slice(app: &App, key: &str, check: impl Fn(&Value) -> bool) -> Value {
    let mut feed = app.feed(Scope::Main);
    feed.subscribe(vec![key.to_string()]);
    let cur = slice(app, key);
    if check(&cur) {
        return cur;
    }
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match feed.next().await {
                Some(ServerMsg::Slice(msg)) if msg.key.as_ref() == key => {
                    if check(&msg.value) {
                        return (*msg.value).clone();
                    }
                }
                Some(_) => {}
                None => panic!("feed closed waiting on {key}"),
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting on {key}, last={}", slice(app, key)))
}
