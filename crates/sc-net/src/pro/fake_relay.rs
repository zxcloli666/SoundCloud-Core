mod answers;
mod http;
mod stage;
mod stages;

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::{TcpListener, TcpStream};

use answers::{Opening, opened, piece};
use http::{empty, json_reply, read_body, read_head, split_target, write_reply};
use stage::Stage;
use stages::{Size, create, put, status};

use super::ProClient;
use crate::edge::{self, Edge};

const FORGOTTEN: usize = 1024;
const NODE: &str = "p1.pro.scnative.dev";

type Shared = Arc<Mutex<Relay>>;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Staging,
    Old,
    ForgetsOnce,
    RefusesOpen,
    Vanishes,
    #[allow(dead_code)]
    Forwards,
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

#[derive(Clone)]
pub struct Seen {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
}

impl Seen {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(seen, _)| seen.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

#[derive(Default)]
struct Relay {
    stages: HashMap<String, Stage>,
    answers: HashMap<String, Vec<u8>>,
    delivered: Vec<Vec<u8>>,
    seen: Vec<Seen>,
    replies: VecDeque<Reply>,
    stages_opened: usize,
    opens: usize,
    parts: usize,
    forgot: bool,
    on_part: Option<Box<dyn FnOnce() + Send>>,
    idle: Option<Duration>,
    failing_opens: usize,
    stage_refusal: Option<u16>,
}

impl Relay {
    fn sweep(&mut self) {
        if let Some(idle) = self.idle {
            self.stages
                .retain(|_, stage| stage.touched.elapsed() < idle);
        }
    }

    fn stage(&mut self, id: &str) -> Option<&mut Stage> {
        self.sweep();
        let stage = self.stages.get_mut(id)?;
        stage.touched = Instant::now();
        Some(stage)
    }

    fn take(&mut self, id: &str, kind: Kind) -> Result<Vec<u8>, u16> {
        let forget = kind == Kind::ForgetsOnce && !self.forgot;
        let stage = self.stage(id).ok_or(404u16)?;
        if forget {
            stage.forget(FORGOTTEN);
        }
        self.forgot |= forget;
        let stage = self.stages.get(id).ok_or(404u16)?;
        if !stage.missing().is_empty() {
            return Err(409);
        }
        self.stages.remove(id).map(|stage| stage.bytes).ok_or(404)
    }
}

pub struct FakeRelay {
    pub url: String,
    relay: Shared,
}

impl FakeRelay {
    fn read<T>(&self, read: impl FnOnce(&Relay) -> T) -> T {
        read(&self.relay.lock().unwrap())
    }

    pub fn delivered(&self) -> Vec<Vec<u8>> {
        self.read(|relay| relay.delivered.clone())
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.read(|relay| relay.seen.clone())
    }

    pub fn reply(&self, reply: Reply) {
        self.relay.lock().unwrap().replies.push_back(reply);
    }

    pub fn route(&self) -> String {
        edge::pro_route(&format!("http://{NODE}:{}", self.addr().port()))
    }

    pub fn pro(&self, edge: Edge) -> ProClient {
        let client = wreq::Client::builder()
            .no_proxy()
            .resolve(NODE, self.addr())
            .pool_max_idle_per_host(0)
            .build()
            .unwrap();
        ProClient::from_client(client, edge)
    }

    fn addr(&self) -> SocketAddr {
        self.url.trim_start_matches("http://").parse().unwrap()
    }

    pub fn stages_opened(&self) -> usize {
        self.read(|relay| relay.stages_opened)
    }

    pub fn stages_left(&self) -> usize {
        self.read(|relay| relay.stages.len())
    }

    pub fn opens(&self) -> usize {
        self.read(|relay| relay.opens)
    }

    pub fn parts(&self) -> usize {
        self.read(|relay| relay.parts)
    }

    pub fn idle(&self, idle: Duration) {
        self.relay.lock().unwrap().idle = Some(idle);
    }

    pub fn fail_opens(&self, count: usize) {
        self.relay.lock().unwrap().failing_opens = count;
    }

    pub fn on_first_part(&self, hook: impl FnOnce() + Send + 'static) {
        self.relay.lock().unwrap().on_part = Some(Box::new(hook));
    }

    pub fn refuse_stages(&self, status: u16) {
        self.relay.lock().unwrap().stage_refusal = Some(status);
    }
}

pub async fn serve(kind: Kind) -> FakeRelay {
    let relay = Shared::default();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let shared = relay.clone();
    tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            let shared = shared.clone();
            tokio::spawn(handle(socket, shared, kind));
        }
    });
    FakeRelay {
        url: format!("http://{addr}"),
        relay,
    }
}

async fn handle(mut socket: TcpStream, relay: Shared, kind: Kind) {
    let Some((method, target, content_len, leftover)) = read_head(&mut socket).await else {
        return;
    };
    let (path, query) = split_target(&target);
    let reply = match (method.as_str(), path) {
        ("POST", "/stage") => {
            let body = read_body(&mut socket, leftover, content_len).await;
            match serde_json::from_slice::<Size>(&body) {
                Ok(asked) => create(&relay, kind, asked.size),
                Err(_) => empty(400),
            }
        }
        ("PUT", p) if p.starts_with("/stage/") => {
            let id = p.trim_start_matches("/stage/").to_string();
            put(&mut socket, relay, kind, id, query, leftover, content_len).await
        }
        ("GET", p) if p.starts_with("/stage/") => {
            let id = p.trim_start_matches("/stage/");
            status(&relay, id)
        }
        ("DELETE", p) if p.starts_with("/stage/") => {
            let id = p.trim_start_matches("/stage/");
            relay.lock().unwrap().stages.remove(id);
            empty(204)
        }
        ("POST", "/open") => {
            let body = read_body(&mut socket, leftover, content_len).await;
            match serde_json::from_slice::<Opening>(&body) {
                Ok(asked) => opened(relay, kind, asked).await,
                Err(_) => empty(400),
            }
        }
        ("GET", p) if p.starts_with("/take/") => {
            let id = p.trim_start_matches("/take/");
            piece(&relay, id, &query)
        }
        ("DELETE", p) if p.starts_with("/take/") => empty(200),
        _ => empty(404),
    };
    write_reply(&mut socket, reply).await;
}
