use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use sc_api::testing::Gate;
use sc_app::Span;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

#[derive(Clone)]
pub enum VideoReply {
    Bytes(Vec<u8>),
    Chunked {
        first: Vec<u8>,
        second: Vec<u8>,
        gate: Gate,
    },
    HoldHeaders {
        data: Vec<u8>,
        gate: Gate,
    },
    Status(u16),
    StallBody {
        total: usize,
        first: Vec<u8>,
        gate: Gate,
    },
}

type HitLog = Arc<Mutex<Vec<(String, Option<String>)>>>;

#[derive(Clone)]
pub struct VideoServer {
    pub base: String,
    files: Arc<Mutex<HashMap<String, VideoReply>>>,
    hits: HitLog,
}

impl VideoServer {
    pub async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let files: Arc<Mutex<HashMap<String, VideoReply>>> = Arc::new(Mutex::new(HashMap::new()));
        let hits: HitLog = Arc::new(Mutex::new(Vec::new()));
        let files_ref = files.clone();
        let hits_ref = hits.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                let files = files_ref.clone();
                let hits = hits_ref.clone();
                tokio::spawn(serve_conn(socket, files, hits));
            }
        });
        Self { base, files, hits }
    }

    pub fn put(&self, name: &str, reply: VideoReply) -> String {
        self.files
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(format!("/video/{name}"), reply);
        format!("{}/video/{name}", self.base)
    }

    pub fn hits(&self, name: &str) -> usize {
        let target = format!("/video/{name}");
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|(path, _)| *path == target)
            .count()
    }
}

async fn serve_conn(
    mut socket: TcpStream,
    files: Arc<Mutex<HashMap<String, VideoReply>>>,
    hits: HitLog,
) {
    let Some((path, range)) = read_request(&mut socket).await else {
        return;
    };
    hits.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push((path.clone(), range.clone()));
    let reply = files
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&path)
        .cloned();
    match reply {
        None => {
            let _ = socket
                .write_all(
                    b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
                )
                .await;
        }
        Some(VideoReply::Status(code)) => {
            let head =
                format!("HTTP/1.1 {code} Err\r\ncontent-length: 0\r\nconnection: close\r\n\r\n");
            let _ = socket.write_all(head.as_bytes()).await;
        }
        Some(VideoReply::Bytes(data)) => {
            write_range(&mut socket, &data, range.as_deref()).await;
        }
        Some(VideoReply::HoldHeaders { data, gate }) => {
            wait_gate(&gate).await;
            write_range(&mut socket, &data, range.as_deref()).await;
        }
        Some(VideoReply::Chunked {
            first,
            second,
            gate,
        }) => {
            write_chunked(&mut socket, &first, &second, &gate, range.as_deref()).await;
        }
        Some(VideoReply::StallBody { total, first, gate }) => {
            let head = format!(
                "HTTP/1.1 206 Partial Content\r\ncontent-type: video/mp4\r\ncontent-length: {total}\r\ncontent-range: bytes 0-{}/{total}\r\nconnection: close\r\n\r\n",
                total - 1
            );
            let _ = socket.write_all(head.as_bytes()).await;
            let _ = socket.write_all(&first).await;
            let _ = socket.flush().await;
            wait_gate(&gate).await;
        }
    }
    let _ = socket.shutdown().await;
}

async fn write_chunked(
    socket: &mut TcpStream,
    first: &[u8],
    second: &[u8],
    gate: &Gate,
    range: Option<&str>,
) {
    let mut full = Vec::with_capacity(first.len() + second.len());
    full.extend_from_slice(first);
    full.extend_from_slice(second);
    let total = full.len() as u64;
    let Some(span) = Span::of(range, total) else {
        let head = format!(
            "HTTP/1.1 416 Range Not Satisfiable\r\ncontent-range: bytes */{total}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
        let _ = socket.write_all(head.as_bytes()).await;
        return;
    };
    let head = range_head(span);
    let _ = socket.write_all(head.as_bytes()).await;
    let start = span.start as usize;
    let end = (span.start + span.count) as usize;
    let split = first.len();
    if start < split {
        let _ = socket.write_all(&full[start..end.min(split)]).await;
        let _ = socket.flush().await;
    }
    if end > split {
        wait_gate(gate).await;
        let _ = socket.write_all(&full[start.max(split)..end]).await;
        let _ = socket.flush().await;
    }
}

async fn wait_gate(gate: &Gate) {
    let holder = sc_api::testing::Server::start({
        let gate = gate.clone();
        move |_| sc_api::testing::Reply::json(200, "{}").until(&gate)
    })
    .await;
    let client = sc_net::wreq::Client::builder().no_proxy().build().unwrap();
    let _ = client.get(&holder.base).send().await;
}

async fn write_range(socket: &mut TcpStream, data: &[u8], range: Option<&str>) {
    let total = data.len() as u64;
    let Some(span) = Span::of(range, total) else {
        let head = format!(
            "HTTP/1.1 416 Range Not Satisfiable\r\ncontent-range: bytes */{total}\r\ncontent-length: 0\r\nconnection: close\r\n\r\n"
        );
        let _ = socket.write_all(head.as_bytes()).await;
        return;
    };
    let head = range_head(span);
    let _ = socket.write_all(head.as_bytes()).await;
    let start = span.start as usize;
    let end = (span.start + span.count) as usize;
    let _ = socket.write_all(&data[start..end]).await;
}

fn range_head(span: Span) -> String {
    if span.partial {
        format!(
            "HTTP/1.1 206 Partial Content\r\ncontent-type: video/mp4\r\ncontent-length: {}\r\ncontent-range: bytes {}-{}/{}\r\naccept-ranges: bytes\r\nconnection: close\r\n\r\n",
            span.count,
            span.start,
            span.start + span.count - 1,
            span.len
        )
    } else {
        format!(
            "HTTP/1.1 200 OK\r\ncontent-type: video/mp4\r\ncontent-length: {}\r\naccept-ranges: bytes\r\nconnection: close\r\n\r\n",
            span.count
        )
    }
}

async fn read_request(socket: &mut TcpStream) -> Option<(String, Option<String>)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 2048];
    let end = loop {
        if let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
    };
    let head = String::from_utf8_lossy(&raw[..end]);
    let mut lines = head.split("\r\n");
    let first = lines.next()?;
    let path = first.split_whitespace().nth(1)?.to_string();
    let range = lines.find_map(|line| {
        let (k, v) = line.split_once(':')?;
        k.trim()
            .eq_ignore_ascii_case("range")
            .then(|| v.trim().to_string())
    });
    Some((path, range))
}
