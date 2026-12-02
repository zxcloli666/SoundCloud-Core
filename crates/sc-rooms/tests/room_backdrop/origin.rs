use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use sc_chat::Tier;
use sc_chat::api::{BindSigner, CallOptions, Exchange, Identity, Signer};
use sc_chat::channel::{InnerAnswer, InnerCall, OckPin};
use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::ock::OckSecret;
use sc_chat::sc_chat_wire::prost::Message;
use sc_chat::sc_chat_wire::proto::{Header, Inner, InnerResponse};
use sc_chat::sc_chat_wire::random_bytes;
use sc_chat::sc_chat_wire::seal::open_request;
use sc_chat::testkit::fixtures::{answer, device};
use sc_chat::testkit::{DEVICE, START_MS, Server};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use uuid::Uuid;

use super::support::{INC, QUOTA};

struct RawHit {
    path: String,
    body: Vec<u8>,
}

async fn read_raw(stream: &mut TcpStream) -> Option<RawHit> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let head_end;
    loop {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            head_end = pos + 4;
            break;
        }
    }
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let path = head
        .lines()
        .next()?
        .split_whitespace()
        .nth(1)?
        .split('?')
        .next()?
        .to_owned();
    let len = head
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .and_then(|(_, v)| v.trim().parse::<usize>().ok())
        .unwrap_or(0);
    while buf.len() < head_end + len {
        let n = stream.read(&mut chunk).await.ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    Some(RawHit {
        path,
        body: buf[head_end..head_end + len.min(buf.len() - head_end)].to_vec(),
    })
}

async fn write_raw(stream: &mut TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(head.as_bytes()).await;
    let _ = stream.write_all(body).await;
    let _ = stream.shutdown().await;
}

pub struct Bucket {
    pub base: String,
    objects: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    open: watch::Sender<bool>,
}

impl Bucket {
    pub async fn start() -> Self {
        let objects: Arc<Mutex<HashMap<String, Vec<u8>>>> = Arc::default();
        let open = watch::Sender::new(true);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let shelf = objects.clone();
        let gate = open.subscribe();
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let shelf = shelf.clone();
                let mut gate = gate.clone();
                tokio::spawn(async move {
                    let Some(hit) = read_raw(&mut stream).await else {
                        return;
                    };
                    if hit.body.is_empty() {
                        let found = shelf.lock().unwrap().get(&hit.path).cloned();
                        match found {
                            Some(bytes) => write_raw(&mut stream, 200, &bytes).await,
                            None => write_raw(&mut stream, 404, &[]).await,
                        }
                    } else {
                        let _ = gate.wait_for(|open| *open).await;
                        shelf.lock().unwrap().insert(hit.path, hit.body);
                        write_raw(&mut stream, 200, &[]).await;
                    }
                });
            }
        });
        Self {
            base,
            objects,
            open,
        }
    }

    pub fn hold(&self) {
        self.open.send_replace(false);
    }

    pub fn release(&self) {
        self.open.send_replace(true);
    }

    pub fn put(&self, id: Uuid, bytes: Vec<u8>) {
        self.objects
            .lock()
            .unwrap()
            .insert(format!("/obj/{id}"), bytes);
    }

    pub fn url(&self, id: Uuid) -> String {
        format!("{}/obj/{id}?X-Amz-Signature=t", self.base)
    }

    pub fn reserved(&self, image: Uuid) -> Value {
        json!({
            "id": image,
            "put": {"url": self.url(image), "headers": {}},
            "expires_in_s": 600,
            "used": 0,
            "quota": QUOTA,
        })
    }
}

pub struct ChatOrigin {
    pub base: String,
    pin: OckPin,
}

impl ChatOrigin {
    pub async fn start(server: Arc<Server>, bucket_base: String) -> Self {
        let seed = random_bytes::<32>().unwrap();
        let secret = Arc::new(OckSecret::from_bytes(&seed).unwrap());
        let pin = (1, secret.public());
        let keys = Arc::new(DeviceKeys::generate().unwrap());
        let synced = Arc::new(Mutex::new(false));
        let bucket_base = Arc::new(bucket_base);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (secret, keys, server, synced, bucket_base) = (
                    secret.clone(),
                    keys.clone(),
                    server.clone(),
                    synced.clone(),
                    bucket_base.clone(),
                );
                tokio::spawn(async move {
                    let Some(hit) = read_raw(&mut stream).await else {
                        return;
                    };
                    let Ok(opened) = open_request(&hit.body, &secret) else {
                        write_raw(&mut stream, 400, &[]).await;
                        return;
                    };
                    let inner = Inner::decode(opened.inner.as_slice()).unwrap();
                    let answered = if inner.method == "GET" && inner.path == "/chat/devices" {
                        Ok(InnerAnswer {
                            status: 200,
                            headers: Vec::new(),
                            body: serde_json::to_vec(&json!([device(
                                DEVICE, START_MS, true, true
                            )]))
                            .unwrap(),
                        })
                    } else if inner.method == "POST" && inner.path == "/chat/media/urls" {
                        let req: Value = serde_json::from_slice(&inner.body).unwrap_or_default();
                        let items: Vec<Value> = req["ids"]
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter_map(|id| id.as_str())
                            .map(|id| {
                                json!({
                                    "state": "ok",
                                    "id": id,
                                    "url": format!("{bucket_base}/obj/{id}?X-Amz-Signature=t"),
                                })
                            })
                            .collect();
                        Ok(InnerAnswer {
                            status: 200,
                            headers: Vec::new(),
                            body: serde_json::to_vec(&json!({
                                "expires_in_s": 900,
                                "items": items,
                            }))
                            .unwrap(),
                        })
                    } else if inner.method == "POST" && inner.path == "/chat/sync" {
                        let first = {
                            let mut done = synced.lock().unwrap();
                            let was = !*done;
                            *done = true;
                            was
                        };
                        if first {
                            Ok(InnerAnswer {
                                status: 200,
                                headers: Vec::new(),
                                body: serde_json::to_vec(&answer(1, INC, Vec::new())).unwrap(),
                            })
                        } else {
                            std::future::pending().await
                        }
                    } else {
                        let signer = match inner.bind {
                            Some(_) => Signer::Bind(BindSigner {
                                device_id: Uuid::nil(),
                                keys: keys.clone(),
                                target_session: None,
                            }),
                            None => Signer::Device(Identity {
                                session_id: inner.session_id.clone().unwrap_or_default(),
                                device_id: Uuid::nil(),
                                keys: keys.clone(),
                            }),
                        };
                        let call = InnerCall {
                            method: inner.method,
                            path: inner.path,
                            query: inner.query,
                            body: inner.body,
                        };
                        Exchange::exchange(
                            server.as_ref(),
                            &call,
                            &signer,
                            Tier::Direct,
                            &CallOptions::default(),
                        )
                        .await
                    };
                    let Ok(ans) = answered else {
                        write_raw(&mut stream, 502, &[]).await;
                        return;
                    };
                    let mut headers: Vec<Header> = ans
                        .headers
                        .into_iter()
                        .map(|(name, value)| Header { name, value })
                        .collect();
                    headers.push(Header {
                        name: "content-type".to_owned(),
                        value: "application/json".to_owned(),
                    });
                    let response = InnerResponse {
                        status: u32::from(ans.status),
                        headers,
                        body: ans.body,
                    };
                    let sealed = opened
                        .response_key
                        .seal(
                            &opened.enc,
                            random_bytes().unwrap(),
                            &response.encode_to_vec(),
                        )
                        .unwrap();
                    write_raw(&mut stream, 200, &sealed).await;
                });
            }
        });
        Self { base, pin }
    }

    pub fn pin(&self) -> OckPin {
        self.pin
    }
}
