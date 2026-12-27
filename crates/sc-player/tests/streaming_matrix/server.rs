use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

#[derive(Clone, Debug)]
pub struct Hit {
    pub path: String,
    pub range: Option<String>,
    pub host: String,
}

#[derive(Clone, Debug)]
pub struct RecordedHit {
    pub hit: Hit,
    pub status: u16,
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub chunked: bool,
    pub rate_bps: Option<u64>,
    pub cut_after: Option<usize>,
    pub gate: Option<watch::Receiver<bool>>,
}

impl Reply {
    pub fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: Vec::new(),
            chunked: false,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
            chunked: false,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn redirect(location: &str) -> Self {
        Self {
            status: 307,
            headers: vec![("location".into(), location.into())],
            body: Vec::new(),
            chunked: false,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn range(full: &[u8], hit: &Hit, content_type: &str) -> Self {
        let total = full.len();
        if let Some((start, end)) = hit.range.as_deref().and_then(|raw| parse_range(raw, total)) {
            let slice = full[start..=end].to_vec();
            return Self {
                status: 206,
                headers: vec![
                    ("content-type".into(), content_type.into()),
                    ("accept-ranges".into(), "bytes".into()),
                    (
                        "content-range".into(),
                        format!("bytes {start}-{end}/{total}"),
                    ),
                ],
                body: slice,
                chunked: false,
                rate_bps: None,
                cut_after: None,
                gate: None,
            };
        }
        Self {
            status: 200,
            headers: vec![
                ("content-type".into(), content_type.into()),
                ("accept-ranges".into(), "bytes".into()),
            ],
            body: full.to_vec(),
            chunked: false,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn full_no_range(body: Vec<u8>, content_type: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type".into(), content_type.into())],
            body,
            chunked: false,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn chunked_stream(body: Vec<u8>, content_type: &str) -> Self {
        Self {
            status: 200,
            headers: vec![("content-type".into(), content_type.into())],
            body,
            chunked: true,
            rate_bps: None,
            cut_after: None,
            gate: None,
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    pub fn rate_bps(mut self, bps: u64) -> Self {
        self.rate_bps = Some(bps);
        self
    }

    pub fn cut_after(mut self, bytes: usize) -> Self {
        self.cut_after = Some(bytes);
        self
    }

    pub fn wait_on(mut self, gate: watch::Receiver<bool>) -> Self {
        self.gate = Some(gate);
        self
    }
}

pub fn parse_range(header: &str, total: usize) -> Option<(usize, usize)> {
    let span = header.trim().strip_prefix("bytes=")?;
    let (start_s, end_s) = span.split_once('-')?;
    let start: usize = start_s.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end_s.is_empty() {
        total - 1
    } else {
        end_s.parse::<usize>().ok()?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}

type Handler = dyn Fn(&Hit) -> Reply + Send + Sync;

#[derive(Clone)]
pub struct Server {
    pub base: String,
    hits: Arc<Mutex<Vec<RecordedHit>>>,
}

impl Server {
    pub async fn start(handler: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(Mutex::new(Vec::new()));
        let handler: Arc<Handler> = Arc::new(handler);
        let recorded = hits.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, handler.clone(), recorded.clone()));
            }
        });
        Self { base, hits }
    }

    pub fn hits(&self) -> Vec<RecordedHit> {
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn range_206_count(&self, path_prefix: &str) -> usize {
        self.hits()
            .into_iter()
            .filter(|rec| rec.hit.path.starts_with(path_prefix) && rec.status == 206)
            .count()
    }

    pub fn range_starts(&self, path_prefix: &str) -> Vec<u64> {
        self.hits()
            .into_iter()
            .filter(|rec| rec.hit.path.starts_with(path_prefix) && rec.status == 206)
            .filter_map(|rec| {
                let raw = rec.hit.range?;
                let span = raw.strip_prefix("bytes=")?;
                span.split_once('-')?.0.parse::<u64>().ok()
            })
            .collect()
    }
}

async fn serve(mut socket: TcpStream, handler: Arc<Handler>, hits: Arc<Mutex<Vec<RecordedHit>>>) {
    let Some(hit) = read_hit(&mut socket).await else {
        return;
    };
    let reply = handler(&hit);
    hits.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(RecordedHit {
            hit,
            status: reply.status,
        });
    if let Some(mut gate) = reply.gate {
        let _ = gate.wait_for(|open| *open).await;
    }
    let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
    if reply.chunked {
        head.push_str("transfer-encoding: chunked\r\n");
    } else {
        head.push_str(&format!("content-length: {}\r\n", reply.body.len()));
    }
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    if socket.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    let body = match reply.cut_after {
        Some(limit) => &reply.body[..limit.min(reply.body.len())],
        None => &reply.body[..],
    };
    let chunk_size = match reply.rate_bps {
        Some(bps) if bps <= 256 * 1024 => 8 * 1024,
        Some(_) => 16 * 1024,
        None => 64 * 1024,
    };
    let started = Instant::now();
    let mut sent = 0usize;
    for chunk in body.chunks(chunk_size) {
        if reply.chunked {
            let prefix = format!("{:x}\r\n", chunk.len());
            if socket.write_all(prefix.as_bytes()).await.is_err()
                || socket.write_all(chunk).await.is_err()
                || socket.write_all(b"\r\n").await.is_err()
            {
                return;
            }
        } else if socket.write_all(chunk).await.is_err() {
            return;
        }
        let _ = socket.flush().await;
        sent += chunk.len();
        if let Some(bps) = reply.rate_bps
            && bps > 0
        {
            let target = Duration::from_secs_f64(sent as f64 / bps as f64);
            let elapsed = started.elapsed();
            if target > elapsed {
                tokio::time::sleep(target - elapsed).await;
            }
        }
    }
    if reply.cut_after.is_some() {
        return;
    }
    if reply.chunked {
        let _ = socket.write_all(b"0\r\n\r\n").await;
    }
    let _ = socket.shutdown().await;
}

async fn read_hit(socket: &mut TcpStream) -> Option<Hit> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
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
    let mut first = lines.next()?.split(' ');
    let _method = first.next()?;
    let path = first.next()?.to_string();
    let mut range = None;
    let mut host = String::new();
    for line in lines {
        if let Some((name, value)) = line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("range") {
                range = Some(value.trim().to_string());
            } else if name.trim().eq_ignore_ascii_case("host") {
                host = value.trim().to_string();
            }
        }
    }
    Some(Hit { path, range, host })
}
