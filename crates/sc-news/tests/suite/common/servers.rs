#![allow(dead_code)]

use std::collections::HashMap;
use std::net::{Ipv4Addr, TcpListener as StdTcpListener};
use std::sync::{Arc, Mutex, PoisonError};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

pub struct DirectServer {
    pub base: String,
    files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    hits: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl DirectServer {
    pub async fn start() -> Self {
        let files: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let map = Arc::clone(&files);
        let log = Arc::clone(&hits);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let map = Arc::clone(&map);
                let log = Arc::clone(&log);
                tokio::spawn(async move {
                    let Some(path) = read_path(&socket).await else {
                        return;
                    };
                    log.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path.clone());
                    let key = path.trim_start_matches('/').to_owned();
                    let found = map
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&key)
                        .cloned();
                    match found {
                        Some(bytes) => write_reply(socket, 200, &bytes).await,
                        None => write_reply(socket, 404, b"").await,
                    }
                });
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            files,
            hits,
            task,
        }
    }

    pub fn put(&self, path: &str, bytes: impl Into<Vec<u8>>) {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(path.trim_start_matches('/').to_owned(), bytes.into());
    }

    pub fn set_index(&self, index: &Value) {
        self.put(
            "refs/heads/news-dist/v1/index.json",
            serde_json::to_vec(index).unwrap(),
        );
    }

    pub fn hits(&self) -> Vec<String> {
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for DirectServer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

pub struct MirrorServer {
    pub base: String,
    targets: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    requests: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl MirrorServer {
    pub async fn start() -> Self {
        let targets: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::new(Mutex::new(HashMap::new()));
        let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let map = Arc::clone(&targets);
        let reqs = Arc::clone(&requests);
        let task = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let map = Arc::clone(&map);
                let reqs = Arc::clone(&reqs);
                tokio::spawn(async move {
                    let Some(path) = read_path(&socket).await else {
                        return;
                    };
                    reqs.lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .push(path.clone());
                    let Some(encoded) = path.strip_prefix("/x-target/") else {
                        write_reply(socket, 404, b"").await;
                        return;
                    };
                    let Ok(bytes) = BASE64.decode(encoded.as_bytes()) else {
                        write_reply(socket, 400, b"").await;
                        return;
                    };
                    let Ok(url) = String::from_utf8(bytes) else {
                        write_reply(socket, 400, b"").await;
                        return;
                    };
                    let found = map
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .get(&url)
                        .cloned();
                    match found {
                        Some(body) => write_reply(socket, 200, &body).await,
                        None => write_reply(socket, 404, b"").await,
                    }
                });
            }
        });
        Self {
            base: format!("http://127.0.0.1:{port}"),
            targets,
            requests,
            task,
        }
    }

    pub fn put_target(&self, url: &str, bytes: impl Into<Vec<u8>>) {
        self.targets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(url.to_owned(), bytes.into());
    }

    pub fn requests(&self) -> Vec<String> {
        self.requests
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

async fn write_reply(mut socket: TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(body).await;
    let _ = socket.shutdown().await;
    let _ = socket.read(&mut [0u8; 16]).await;
}
