use std::f32::consts::TAU;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;

const RATE: u32 = 22_050;

#[derive(Clone, Debug)]
pub struct Hit {
    pub method: String,
    pub path: String,
    pub body: String,
}

#[derive(Clone, Copy)]
pub struct Trickle {
    pub chunk: usize,
    pub every: Duration,
    pub stop_after: Option<usize>,
    pub announced: bool,
}

pub struct Reply {
    pub trickle: Option<Trickle>,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub delay: Duration,
    pub gate: Option<Arc<Semaphore>>,
}

impl Reply {
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            trickle: None,
            status,
            headers: vec![("content-type".into(), "application/json".into())],
            body: body.as_bytes().to_vec(),
            delay: Duration::ZERO,
            gate: None,
        }
    }

    pub fn audio(seconds: f32) -> Self {
        Self {
            trickle: None,
            status: 200,
            headers: vec![
                ("content-type".into(), "audio/wav".into()),
                ("x-audio-quality".into(), "hq".into()),
            ],
            body: wav(seconds),
            delay: Duration::ZERO,
            gate: None,
        }
    }

    pub fn garbage() -> Self {
        let mut body = b"ID3".to_vec();
        body.resize(16_384, 0);
        Self {
            body,
            ..Self::audio(0.0)
        }
    }

    pub fn redirect(location: &str) -> Self {
        Self {
            trickle: None,
            status: 307,
            headers: vec![("location".into(), location.into())],
            body: Vec::new(),
            delay: Duration::ZERO,
            gate: None,
        }
    }

    pub fn after(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }

    pub fn trickled(mut self, trickle: Trickle) -> Self {
        self.trickle = Some(trickle);
        self
    }

    pub fn held(mut self, gate: &Arc<Semaphore>) -> Self {
        self.gate = Some(gate.clone());
        self
    }
}

type Answer = dyn Fn(&Hit) -> Reply + Send + Sync;

#[derive(Clone)]
pub struct Server {
    pub base: String,
    hits: Arc<Mutex<Vec<Hit>>>,
}

impl Server {
    pub async fn start(answer: impl Fn(&Hit) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let hits = Arc::new(Mutex::new(Vec::new()));
        let answer: Arc<Answer> = Arc::new(answer);
        let seen = hits.clone();
        tokio::spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, answer.clone(), seen.clone()));
            }
        });
        Self { base, hits }
    }

    pub fn hits(&self, method: &str, path: &str) -> Vec<Hit> {
        self.hits
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .filter(|hit| hit.method == method && hit.path.split('?').next() == Some(path))
            .cloned()
            .collect()
    }

    pub fn bodies(&self, method: &str, path: &str) -> Vec<serde_json::Value> {
        self.hits(method, path)
            .iter()
            .filter_map(|hit| serde_json::from_str(&hit.body).ok())
            .collect()
    }
}

async fn serve(mut socket: TcpStream, answer: Arc<Answer>, hits: Arc<Mutex<Vec<Hit>>>) {
    let Some(hit) = read_hit(&mut socket).await else {
        return;
    };
    hits.lock()
        .unwrap_or_else(PoisonError::into_inner)
        .push(hit.clone());
    let reply = answer(&hit);
    if !reply.delay.is_zero() {
        tokio::time::sleep(reply.delay).await;
    }
    if let Some(gate) = &reply.gate {
        let _ = gate.acquire().await;
    }
    let announced = reply.trickle.is_none_or(|trickle| trickle.announced);
    let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
    if announced {
        head.push_str(&format!("content-length: {}\r\n", reply.body.len()));
    }
    for (name, value) in &reply.headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("\r\n");
    let _ = socket.write_all(head.as_bytes()).await;
    let Some(trickle) = reply.trickle else {
        let _ = socket.write_all(&reply.body).await;
        let _ = socket.shutdown().await;
        return;
    };
    for (sent, chunk) in reply.body.chunks(trickle.chunk).enumerate() {
        if trickle.stop_after == Some(sent) {
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
        let _ = socket.write_all(chunk).await;
        let _ = socket.flush().await;
        tokio::time::sleep(trickle.every).await;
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
    let head = String::from_utf8_lossy(&raw[..end]).into_owned();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let path = first.next()?.to_string();
    let length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = raw[end + 4..].to_vec();
    while body.len() < length {
        let read = socket.read(&mut buf).await.ok()?;
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buf[..read]);
    }
    Some(Hit {
        method,
        path,
        body: String::from_utf8_lossy(&body).into_owned(),
    })
}

pub fn wav(seconds: f32) -> Vec<u8> {
    let frames = (RATE as f32 * seconds) as usize;
    let data_len = (frames * 2) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend(b"RIFF");
    bytes.extend((36 + data_len).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data_len.to_le_bytes());
    for frame in 0..frames {
        let value = (frame as f32 / RATE as f32 * 440.0 * TAU).sin() * 0.3;
        bytes.extend(((value * i16::MAX as f32) as i16).to_le_bytes());
    }
    bytes
}
