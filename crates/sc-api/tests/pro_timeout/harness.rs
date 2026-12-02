use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sc_api::testing::endpoints;
use sc_api::{Api, ApiError, Hosts};
use sc_net::wreq::{Proxy, Uri};
use sc_net::{Net, NetConfig, NetKind, SystemProxy};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{Notify, mpsc, oneshot};
use tokio::task::JoinHandle;

use crate::common::Rig;

pub const SHORT: Duration = Duration::from_secs(8);
pub const PRO: Duration = Duration::from_secs(20);
pub const WAIT: Duration = Duration::from_secs(30);
pub const PRO_HOST: &str = "p1.pro.scnative.dev:443";
pub const RELAY_HOST: &str = "api.r1.relay.scnative.dev:443";

struct ScnativeProxy(String);

impl SystemProxy for ScnativeProxy {
    fn proxy_for(&self, uri: &Uri) -> Option<Proxy> {
        uri.host()
            .is_some_and(|host| host.ends_with(".scnative.dev"))
            .then(|| Proxy::all(&self.0).unwrap())
    }
}

pub struct HoldingProxy {
    pub url: String,
    hold: Arc<AtomicBool>,
    release: Arc<Notify>,
}

impl HoldingProxy {
    pub async fn start(hold: bool) -> (Self, mpsc::UnboundedReceiver<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let hold = Arc::new(AtomicBool::new(hold));
        let release = Arc::new(Notify::new());
        let (tx, rx) = mpsc::unbounded_channel();
        let (flag, stop) = (hold.clone(), release.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve_proxy(socket, tx.clone(), flag.clone(), stop.clone()));
            }
        });
        (Self { url, hold, release }, rx)
    }

    pub fn set_hold(&self, enabled: bool) {
        self.hold.store(enabled, Ordering::SeqCst);
    }
}

impl Drop for HoldingProxy {
    fn drop(&mut self) {
        self.release.notify_waiters();
    }
}

async fn read_head(socket: &mut TcpStream) -> Option<String> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
    }
    Some(String::from_utf8_lossy(&raw).into_owned())
}

fn target_of(head: &str) -> &str {
    head.lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("")
}

async fn serve_proxy(
    mut socket: TcpStream,
    tx: mpsc::UnboundedSender<String>,
    hold: Arc<AtomicBool>,
    release: Arc<Notify>,
) {
    let Some(head) = read_head(&mut socket).await else {
        return;
    };
    if hold.load(Ordering::SeqCst) {
        let _ = tx.send(target_of(&head).to_string());
        release.notified().await;
    } else {
        let reply = b"HTTP/1.1 502 Bad Gateway\r\ncontent-length: 0\r\nconnection: close\r\n\r\n";
        let _ = socket.write_all(reply).await;
    }
}

pub async fn gated_server() -> (String, mpsc::UnboundedReceiver<oneshot::Sender<()>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (tx, rx) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let tx = tx.clone();
            tokio::spawn(async move {
                let Some(head) = read_head(&mut socket).await else {
                    return;
                };
                if target_of(&head) == "/voice/chat" {
                    let (open, wait) = oneshot::channel();
                    let _ = tx.send(open);
                    if wait.await.is_err() {
                        return;
                    }
                }
                let body = r#"{"ok":true}"#;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    (base, rx)
}

pub fn routed_rig(proxy: &HoldingProxy, status: &str) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let mut config = NetConfig::new(dir.path().join("data"), dir.path().join("cache"));
    config.system_proxy = Some(Arc::new(ScnativeProxy(proxy.url.clone())));
    let net = Net::new(config).unwrap();
    let api = Api::new(
        net.clone(),
        endpoints(
            "https://api.scnative.dev",
            "https://api-star.scnative.dev",
            status,
        ),
    );
    Rig { dir, net, api }
}

pub async fn recv_target(seen: &mut mpsc::UnboundedReceiver<String>) -> String {
    tokio::time::timeout(WAIT, seen.recv())
        .await
        .expect("hop never reached the proxy")
        .expect("proxy closed")
}

pub async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
}

pub async fn jump(secs: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(secs)).await;
    tokio::time::resume();
}

pub async fn wait_hosts(api: &Api, check: impl FnMut(&Hosts) -> bool) -> Hosts {
    let mut hosts = api.hosts();
    tokio::time::timeout(WAIT, hosts.wait_for(check))
        .await
        .expect("hosts never reached the expected state")
        .unwrap()
        .clone()
}

pub async fn expect_timeout<T>(task: JoinHandle<Result<T, ApiError>>) {
    match tokio::time::timeout(WAIT, task).await.unwrap().unwrap() {
        Err(ApiError::Net {
            kind: NetKind::Timeout,
            ..
        }) => {}
        Err(other) => panic!("expected timeout, got {other}"),
        Ok(_) => panic!("expected timeout, got ok"),
    }
}
