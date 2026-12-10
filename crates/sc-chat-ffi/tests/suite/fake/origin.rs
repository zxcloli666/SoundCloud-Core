use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sc_chat::channel::OckPin;
use sc_chat::sc_chat_wire::ock::OckSecret;
use sc_chat::sc_chat_wire::prost::Message;
use sc_chat::sc_chat_wire::proto::{Header, Inner, InnerResponse};
use sc_chat::sc_chat_wire::seal::open_request;
use sc_chat::{Tier, TransportRequest, TransportResponse};
use sc_chat_ffi::{ChatTransport, NetFailure};
use serde_json::json;

pub const REQUEST: &str = "7c0c5f7e-0000-4000-8000-000000000001";

pub enum Reply {
    Answer(u32, String),
    Down,
}

pub struct Origin {
    seed: [u8; 32],
    secret: OckSecret,
    script: Mutex<VecDeque<Reply>>,
    seen: Mutex<Vec<Inner>>,
}

impl Origin {
    pub fn new(script: Vec<Reply>) -> Arc<Self> {
        let seed = sc_chat::sc_chat_wire::random_bytes::<32>().unwrap();
        Self::with_seed(seed, script)
    }

    fn with_seed(seed: [u8; 32], script: Vec<Reply>) -> Arc<Self> {
        Arc::new(Self {
            seed,
            secret: OckSecret::from_bytes(&seed).unwrap(),
            script: Mutex::new(script.into()),
            seen: Mutex::new(Vec::new()),
        })
    }

    pub fn beside(other: &Origin, script: Vec<Reply>) -> Arc<Self> {
        Self::with_seed(other.seed, script)
    }

    pub fn pins(&self) -> Vec<OckPin> {
        vec![(1, self.secret.public())]
    }

    pub fn seen<T>(&self, read: impl FnOnce(&[Inner]) -> T) -> T {
        read(&self.seen.lock().unwrap())
    }
}

#[async_trait]
impl ChatTransport for Origin {
    fn tiers(&self) -> Vec<Tier> {
        vec![Tier::Direct]
    }

    async fn exchange(&self, request: TransportRequest) -> Result<TransportResponse, NetFailure> {
        let opened = open_request(&request.envelope, &self.secret).unwrap();
        let inner = Inner::decode(opened.inner.as_slice()).unwrap();
        self.seen.lock().unwrap().push(inner);
        let (status, body) = match self.script.lock().unwrap().pop_front().unwrap() {
            Reply::Down => return Err(NetFailure::Unreachable),
            Reply::Answer(status, body) => (status, body),
        };
        let answer = InnerResponse {
            status,
            headers: vec![Header {
                name: "content-type".to_owned(),
                value: "application/json".to_owned(),
            }],
            body: body.into_bytes(),
        };
        let nonce = sc_chat::sc_chat_wire::random_bytes().unwrap();
        let body = opened
            .response_key
            .seal(&opened.enc, nonce, &answer.encode_to_vec())
            .unwrap();
        Ok(TransportResponse {
            status: 200,
            body,
            retry_after_ms: None,
        })
    }
}

pub fn begun() -> Reply {
    let body =
        json!({ "url": "https://secure.soundcloud.com/authorize", "loginRequestId": REQUEST });
    Reply::Answer(200, body.to_string())
}

pub fn required(seed_byte: u8, effort: u32) -> Reply {
    let seed = URL_SAFE_NO_PAD.encode([seed_byte; 32]);
    let body = json!({ "error": "chat_pow_required", "v": 1, "seed": seed, "effort": effort });
    Reply::Answer(429, body.to_string())
}
