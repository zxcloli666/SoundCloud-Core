#![allow(dead_code)]

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener as StdTcpListener};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use sc_net::wreq::{Proxy, Uri};
use sc_net::{Net, NetConfig, SystemProxy};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

struct DirectOnly;

impl SystemProxy for DirectOnly {
    fn proxy_for(&self, _uri: &Uri) -> Option<Proxy> {
        None
    }
}

#[derive(Clone)]
pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
    pub advertised_len: Option<usize>,
    pub chunked: bool,
}

impl Reply {
    pub fn ok(body: impl Into<Vec<u8>>) -> Self {
        Self {
            status: 200,
            body: body.into(),
            advertised_len: None,
            chunked: false,
        }
    }

    pub fn status(status: u16) -> Self {
        Self {
            status,
            body: Vec::new(),
            advertised_len: None,
            chunked: false,
        }
    }
}

pub struct DirectServer {
    pub base: String,
    files: Arc<Mutex<HashMap<String, Reply>>>,
    task: JoinHandle<()>,
}

impl DirectServer {
    pub async fn start() -> Self {
        let files: Arc<Mutex<HashMap<String, Reply>>> = Arc::new(Mutex::new(HashMap::new()));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let map = Arc::clone(&files);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let map = Arc::clone(&map);
                tokio::spawn(async move {
                    let Some(path) = read_path(&socket).await else {
                        return;
                    };
                    let key = path.trim_start_matches('/').to_owned();
                    let reply = map
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&key)
                        .cloned()
                        .unwrap_or_else(|| Reply::status(404));
                    write_reply(socket, reply).await;
                });
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            files,
            task,
        }
    }

    pub fn put(&self, path: &str, reply: Reply) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.trim_start_matches('/').to_owned(), reply);
    }
}

impl Drop for DirectServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[derive(Clone)]
struct MirrorState {
    targets: Arc<Mutex<HashMap<String, Reply>>>,
    requests: Arc<Mutex<Vec<String>>>,
}

pub struct MirrorServer {
    pub base: String,
    state: MirrorState,
    task: JoinHandle<()>,
}

impl MirrorServer {
    pub async fn start() -> Self {
        let state = MirrorState {
            targets: Arc::new(Mutex::new(HashMap::new())),
            requests: Arc::new(Mutex::new(Vec::new())),
        };
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = state.clone();
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let shared = shared.clone();
                tokio::spawn(async move {
                    let Some(path) = read_path(&socket).await else {
                        return;
                    };
                    shared
                        .requests
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path.clone());
                    let reply = match path.strip_prefix("/x-target/") {
                        Some(encoded) => match BASE64.decode(encoded.as_bytes()) {
                            Ok(bytes) => match String::from_utf8(bytes) {
                                Ok(url) => shared
                                    .targets
                                    .lock()
                                    .unwrap_or_else(PoisonError::into_inner)
                                    .get(&url)
                                    .cloned()
                                    .unwrap_or_else(|| Reply::status(404)),
                                Err(_) => Reply::status(400),
                            },
                            Err(_) => Reply::status(400),
                        },
                        None => Reply::status(404),
                    };
                    write_reply(socket, reply).await;
                });
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            state,
            task,
        }
    }

    pub fn put_target(&self, url: &str, reply: Reply) {
        self.state
            .targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(url.to_owned(), reply);
    }

    pub fn requests(&self) -> Vec<String> {
        self.state
            .requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for MirrorServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub fn closed_base() -> String {
    let listener = StdTcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    format!("http://127.0.0.1:{port}")
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

pub fn make_net(root: &std::path::Path, images_upstream: &str) -> Net {
    let mut cfg = NetConfig::new(root.join("data"), root.join("cache"));
    cfg.images_upstream = images_upstream.to_owned();
    cfg.system_proxy = Some(Arc::new(DirectOnly));
    Net::new(cfg).unwrap()
}

async fn read_path(socket: &TcpStream) -> Option<String> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    loop {
        socket.readable().await.ok()?;
        match socket.try_read(&mut buf) {
            Ok(0) => return None,
            Ok(n) => {
                raw.extend_from_slice(&buf[..n]);
                if raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => continue,
            Err(_) => return None,
        }
    }
    let head = String::from_utf8_lossy(&raw);
    head.lines().next()?.split(' ').nth(1).map(str::to_owned)
}

async fn write_reply(mut socket: TcpStream, reply: Reply) {
    if reply.chunked {
        let head = format!(
            "HTTP/1.1 {} OK\r\ntransfer-encoding: chunked\r\nconnection: close\r\n\r\n",
            reply.status
        );
        let _ = socket.write_all(head.as_bytes()).await;
        if !reply.body.is_empty() {
            let chunk_head = format!("{:x}\r\n", reply.body.len());
            let _ = socket.write_all(chunk_head.as_bytes()).await;
            let _ = socket.write_all(&reply.body).await;
            let _ = socket.write_all(b"\r\n").await;
        }
        let _ = socket.write_all(b"0\r\n\r\n").await;
        let _ = socket.shutdown().await;
        return;
    }
    let len = reply.advertised_len.unwrap_or(reply.body.len());
    let head = format!(
        "HTTP/1.1 {} OK\r\ncontent-length: {len}\r\nconnection: close\r\n\r\n",
        reply.status
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(&reply.body).await;
    let _ = socket.shutdown().await;
    let _ = socket.read(&mut [0u8; 16]).await;
}
