use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;

use crate::sync::lock;

use super::audio;

#[derive(Clone, Debug)]
pub(crate) struct Hit {
    pub path: String,
    pub headers: Vec<(String, String)>,
}

#[derive(Clone)]
pub(crate) struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    cut_after: Option<usize>,
    stall: Option<(usize, Duration)>,
    rate_bps: Option<usize>,
    chunked: bool,
    gate: Option<watch::Receiver<bool>>,
}

impl Reply {
    pub(crate) fn status(status: u16) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: b"reply".to_vec(),
            cut_after: None,
            stall: None,
            rate_bps: None,
            chunked: false,
            gate: None,
        }
    }

    pub(crate) fn body(body: Vec<u8>) -> Self {
        Self {
            body,
            ..Self::status(200)
        }
    }

    pub(crate) fn range(body: Vec<u8>, hit: &Hit) -> Self {
        let total = body.len();
        let range = hit
            .headers
            .iter()
            .find(|(name, _)| name == "range")
            .and_then(|(_, value)| parse_range(value, total));
        match range {
            Some((start, end)) => Self::body(body[start..=end].to_vec())
                .with_status(206)
                .header("accept-ranges", "bytes")
                .header("content-range", &format!("bytes {start}-{end}/{total}")),
            None => Self::body(body).header("accept-ranges", "bytes"),
        }
    }

    pub(crate) fn audio(len: usize) -> Self {
        Self::body(audio(len))
    }

    pub(crate) fn json(status: u16, body: &str) -> Self {
        Self::body(body.as_bytes().to_vec())
            .with_status(status)
            .header("content-type", "application/json")
    }

    pub(crate) fn redirect(location: &str) -> Self {
        Self::status(307).header("location", location)
    }

    fn with_status(mut self, status: u16) -> Self {
        self.status = status;
        self
    }

    pub(crate) fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub(crate) fn cut_after(mut self, bytes: usize) -> Self {
        self.cut_after = Some(bytes);
        self
    }

    pub(crate) fn stall_after(mut self, bytes: usize, pause: Duration) -> Self {
        self.stall = Some((bytes, pause));
        self
    }

    pub(crate) fn rate_bps(mut self, bps: usize) -> Self {
        self.rate_bps = Some(bps);
        self
    }

    pub(crate) fn chunked(mut self) -> Self {
        self.chunked = true;
        self
    }

    pub(crate) fn wait_on(mut self, gate: watch::Receiver<bool>) -> Self {
        self.gate = Some(gate);
        self
    }
}

type Answer = dyn Fn(&Hit) -> Reply + Send + Sync;

pub(crate) struct Server {
    pub base: String,
    hits: Arc<Mutex<Vec<Hit>>>,
    total: Arc<AtomicUsize>,
}

impl Server {
    pub(crate) async fn start(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let answer: Arc<Answer> = Arc::new(answer);
        let hits = Arc::new(Mutex::new(Vec::new()));
        let total = Arc::new(AtomicUsize::new(0));
        let (kept, counted) = (hits.clone(), total.clone());
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, answer.clone(), kept.clone(), counted.clone()));
            }
        });
        Self { base, hits, total }
    }

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub(crate) fn hits(&self) -> Vec<Hit> {
        lock(&self.hits).clone()
    }

    pub(crate) fn total(&self) -> usize {
        self.total.load(Ordering::SeqCst)
    }

    pub(crate) fn count(&self, path: &str) -> usize {
        self.hits()
            .iter()
            .filter(|hit| hit.path.split('?').next() == Some(path))
            .count()
    }
}

async fn serve(
    mut socket: TcpStream,
    answer: Arc<Answer>,
    hits: Arc<Mutex<Vec<Hit>>>,
    total: Arc<AtomicUsize>,
) {
    let Some(hit) = read_hit(&mut socket).await else {
        return;
    };
    total.fetch_add(1, Ordering::SeqCst);
    lock(&hits).push(hit.clone());
    let reply = answer(&hit);
    if let Some(mut gate) = reply.gate {
        while !*gate.borrow_and_update() {
            if gate.changed().await.is_err() {
                return;
            }
        }
    }
    let mut head = if reply.chunked {
        format!(
            "HTTP/1.1 {} X\r\ntransfer-encoding: chunked\r\nconnection: close\r\n",
            reply.status
        )
    } else {
        format!(
            "HTTP/1.1 {} X\r\ncontent-length: {}\r\nconnection: close\r\n",
            reply.status,
            reply.body.len()
        )
    };
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    if socket.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    if reply.chunked {
        write_chunked(&mut socket, &reply.body, reply.rate_bps).await;
        let _ = socket.shutdown().await;
        return;
    }
    if let Some(bytes) = reply.cut_after {
        let slice = &reply.body[..bytes.min(reply.body.len())];
        write_paced(&mut socket, slice, reply.rate_bps).await;
        return;
    }
    if let Some((bytes, pause)) = reply.stall {
        let _ = socket.write_all(&reply.body[..bytes]).await;
        tokio::time::sleep(pause).await;
        let _ = socket.write_all(&reply.body[bytes..]).await;
    } else {
        write_paced(&mut socket, &reply.body, reply.rate_bps).await;
    }
    let _ = socket.shutdown().await;
}

async fn write_paced(socket: &mut TcpStream, body: &[u8], rate_bps: Option<usize>) {
    let Some(bps) = rate_bps.filter(|&bps| bps > 0) else {
        let _ = socket.write_all(body).await;
        return;
    };
    let step = 16 * 1024;
    for chunk in body.chunks(step) {
        if socket.write_all(chunk).await.is_err() {
            return;
        }
        let delay = Duration::from_secs_f64(chunk.len() as f64 / bps as f64);
        tokio::time::sleep(delay).await;
    }
}

async fn write_chunked(socket: &mut TcpStream, body: &[u8], rate_bps: Option<usize>) {
    let step = 16 * 1024;
    for chunk in body.chunks(step) {
        let header = format!("{:x}\r\n", chunk.len());
        if socket.write_all(header.as_bytes()).await.is_err()
            || socket.write_all(chunk).await.is_err()
            || socket.write_all(b"\r\n").await.is_err()
        {
            return;
        }
        if let Some(bps) = rate_bps.filter(|&bps| bps > 0) {
            let delay = Duration::from_secs_f64(chunk.len() as f64 / bps as f64);
            tokio::time::sleep(delay).await;
        }
    }
    let _ = socket.write_all(b"0\r\n\r\n").await;
}

fn parse_range(value: &str, total: usize) -> Option<(usize, usize)> {
    let span = value.trim().strip_prefix("bytes=")?;
    let (start, end) = span.split_once('-')?;
    let start: usize = start.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if end.is_empty() {
        total - 1
    } else {
        end.parse::<usize>().ok()?.min(total - 1)
    };
    (start <= end).then_some((start, end))
}

async fn read_hit(socket: &mut TcpStream) -> Option<Hit> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
    }
    let head = String::from_utf8_lossy(&raw).into_owned();
    let mut lines = head.split("\r\n");
    let path = lines.next()?.split(' ').nth(1)?.to_string();
    let headers = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    Some(Hit { path, headers })
}
