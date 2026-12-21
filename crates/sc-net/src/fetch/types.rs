use bytes::Bytes;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::edge::Tier;
use crate::fail::FailKind;

const MAX_MESSAGE: usize = 400;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct FetchRequest {
    pub id: u32,
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    #[ts(type = "Array<number> | null")]
    pub body: Option<Bytes>,
    #[ts(type = "number | null")]
    pub timeout_ms: Option<u64>,
    pub route: Option<Route>,
    #[serde(default)]
    pub long_poll: bool,
    pub trace: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct Route {
    pub tier: Tier,
    pub origin: String,
    pub attempt: u8,
    #[serde(default)]
    pub last: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub enum NetKind {
    Aborted,
    Timeout,
    Dns,
    Connect,
    Tls,
    Reset,
    Body,
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
#[ts(rename_all = "snake_case")]
pub struct NetFailure {
    pub kind: NetKind,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(untagged, rename_all = "snake_case")]
#[ts(untagged, rename_all = "snake_case")]
pub enum Head {
    #[serde(rename_all = "snake_case")]
    #[ts(rename_all = "snake_case")]
    Answer {
        status: u16,
        status_text: String,
        headers: Vec<(String, String)>,
        url: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        stalled: bool,
    },
    Failed {
        error: NetFailure,
    },
}

impl Head {
    pub fn failed(kind: NetKind, message: impl Into<String>) -> Self {
        let mut message = message.into();
        if message.len() > MAX_MESSAGE {
            let cut = (0..=MAX_MESSAGE)
                .rev()
                .find(|at| message.is_char_boundary(*at))
                .unwrap_or(0);
            message.truncate(cut);
        }
        Self::Failed {
            error: NetFailure { kind, message },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FetchResponse {
    pub head: Head,
    pub body: Vec<u8>,
}

impl FetchResponse {
    pub fn failed(kind: NetKind, message: impl Into<String>) -> Self {
        Self {
            head: Head::failed(kind, message),
            body: Vec::new(),
        }
    }

    pub fn to_frame(&self) -> Vec<u8> {
        frame(&self.head, &self.body)
    }
}

pub fn net_kind(kind: FailKind) -> NetKind {
    match kind {
        FailKind::Dns | FailKind::DnsBogus => NetKind::Dns,
        FailKind::Timeout => NetKind::Timeout,
        FailKind::Refused | FailKind::Unreachable => NetKind::Connect,
        FailKind::Reset | FailKind::Closed => NetKind::Reset,
        FailKind::TlsCert | FailKind::Tls => NetKind::Tls,
        FailKind::Body => NetKind::Body,
        FailKind::Status | FailKind::Other => NetKind::Other,
    }
}

pub fn frame(head: &Head, body: &[u8]) -> Vec<u8> {
    let json = serde_json::to_vec(head).unwrap_or_else(|_| b"{}".to_vec());
    let mut out = Vec::with_capacity(4 + json.len() + body.len());
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(&json);
    out.extend_from_slice(body);
    out
}
