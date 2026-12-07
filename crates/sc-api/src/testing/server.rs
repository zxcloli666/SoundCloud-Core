use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::AbortHandle;

pub const READ_TIMEOUT: Duration = Duration::from_secs(30);
pub const LONG_POLL_MAX: Duration = Duration::from_secs(20);
const MAX_HEAD_BYTES: usize = 64 * 1024;

#[derive(Clone, Debug)]
pub struct Hit {
    pub method: String,
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Hit {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub delay: Duration,
    pub gate: Option<Gate>,
}

#[derive(Clone, Debug)]
pub struct Gate(Arc<Semaphore>);

impl Gate {
    pub fn closed() -> Self {
        Self(Arc::new(Semaphore::new(0)))
    }

    pub fn open(&self) {
        self.0.add_permits(1);
    }

    async fn pass(&self) {
        if let Ok(permit) = self.0.acquire().await {
            permit.forget();
        }
    }
}

impl Reply {
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            content_type: "application/json",
            headers: Vec::new(),
            body: body.to_string(),
            delay: Duration::ZERO,
            gate: None,
        }
    }

    pub fn html(status: u16, body: &str) -> Self {
        Self {
            content_type: "text/html",
            ..Self::json(status, body)
        }
    }

    pub fn header(mut self, name: &str, value: &str) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }

    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn until(mut self, gate: &Gate) -> Self {
        self.gate = Some(gate.clone());
        self
    }
}

type Answer = dyn Fn(&Hit) -> Reply + Send + Sync;

struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone)]
pub struct Server {
    pub base: String,
    hits: Option<Arc<Mutex<Vec<Hit>>>>,
    _task: Option<Arc<AbortOnDrop>>,
}

impl Server {
    pub async fn start(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        Self::start_inner(answer, true, READ_TIMEOUT, LONG_POLL_MAX).await
    }

    pub async fn start_unrecorded(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        Self::start_inner(answer, false, READ_TIMEOUT, LONG_POLL_MAX).await
    }

    async fn start_inner(
        answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static,
        record: bool,
        read_timeout: Duration,
        long_poll_max: Duration,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = record.then(|| Arc::new(Mutex::new(Vec::new())));
        let answer: Arc<Answer> = Arc::new(answer);
        let seen = hits.clone();
        let handle = tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(
                    socket,
                    answer.clone(),
                    seen.clone(),
                    read_timeout,
                    long_poll_max,
                ));
            }
        })
        .abort_handle();
        Self {
            base,
            hits,
            _task: (!record).then(|| Arc::new(AbortOnDrop(handle))),
        }
    }

    pub async fn closed() -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        base
    }

    pub fn hits(&self) -> Vec<Hit> {
        let Some(hits) = &self.hits else {
            return Vec::new();
        };
        hits.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn count(&self, path: &str) -> usize {
        self.hits()
            .iter()
            .filter(|hit| hit.path.split('?').next() == Some(path))
            .count()
    }
}

async fn serve(
    mut socket: TcpStream,
    answer: Arc<Answer>,
    hits: Option<Arc<Mutex<Vec<Hit>>>>,
    read_timeout: Duration,
    long_poll_max: Duration,
) {
    let Ok(Some(hit)) = tokio::time::timeout(read_timeout, read_hit(&mut socket)).await else {
        return;
    };
    if let Some(hits) = &hits {
        hits.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(hit.clone());
    }
    let reply = answer(&hit);
    if let Some(gate) = &reply.gate {
        let open = tokio::select! {
            _ = gate.pass() => true,
            _ = tokio::time::sleep(long_poll_max) => true,
            _ = peer_closed(&mut socket) => false,
        };
        if !open {
            return;
        }
    }
    if !reply.delay.is_zero() {
        tokio::select! {
            _ = tokio::time::sleep(reply.delay) => {}
            _ = peer_closed(&mut socket) => return,
        }
    }
    let mut head = format!(
        "HTTP/1.1 {} X\r\ncontent-type: {}\r\ncontent-length: {}\r\nconnection: close\r\n",
        reply.status,
        reply.content_type,
        reply.body.len()
    );
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    let _ = socket.write_all(reply.body.as_bytes()).await;
    let _ = socket.shutdown().await;
}

async fn peer_closed(socket: &mut TcpStream) {
    let mut byte = [0u8; 1];
    loop {
        match socket.read(&mut byte).await {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
    }
}

async fn read_hit(socket: &mut TcpStream) -> Option<Hit> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let end = loop {
        if let Some(at) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break at;
        }
        if raw.len() >= MAX_HEAD_BYTES {
            return None;
        }
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..read]);
    };
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_string()))
        .collect();
    let length = headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = raw[end + 4..].to_vec();
    while body.len() < length {
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buf[..read]);
    }
    body.truncate(length);
    Some(Hit {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

#[cfg(test)]
#[path = "server_tests.rs"]
mod tests;
