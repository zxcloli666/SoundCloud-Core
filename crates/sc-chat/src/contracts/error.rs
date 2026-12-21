use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

use super::ids::Millis;
use super::traits::TransportError;

pub type ChatResult<T> = Result<T, ChatError>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(
    tag = "code",
    rename_all = "snake_case",
    rename_all_fields = "snake_case"
)]
pub enum ChatError {
    #[error("not a member of the conversation")]
    NotMember,
    #[error("the conversation key epoch is stale")]
    EpochStale,
    #[error("muted until {until}")]
    Muted { until: Millis },
    #[error("slow mode, retry in {retry_ms} ms")]
    SlowMode { retry_ms: u64 },
    #[error("the user is unavailable")]
    Unavailable,
    #[error("too many message requests")]
    RequestLimit,
    #[error("the account is signed in on its maximum number of devices")]
    DeviceCap,
    #[error("sending is limited")]
    SendLimited,
    #[error("reading is limited")]
    ReadLimited,
    #[error("the server is busy, retry in {retry_ms} ms")]
    Busy { retry_ms: u64 },
    #[error("the clock is off, server time {server_now}")]
    Clock { server_now: Millis },
    #[error("the server asks for a proof of work, effort {effort}")]
    PowRequired { seed: Vec<u8>, effort: u32 },
    #[error("the request was replayed")]
    Replay,
    #[error("this device was revoked")]
    DeviceRevoked,
    #[error("the session needs a sealed login")]
    ReloginRequired,
    #[error("the session is bound to another device")]
    SessionBoundOther,
    #[error("this device is too young for that")]
    TooYoung,
    #[error("chat is disabled")]
    Disabled,
    #[error("sending is paused")]
    SendPaused,
    #[error("the media quota is full, {used} of {quota} bytes")]
    QuotaExceeded { used: u64, quota: u64 },
    #[error("sending images needs STAR")]
    MediaStarRequired,
    #[error("images in this room need a STAR host")]
    RoomStarRequired,
    #[error("the room image backdrop is paused until {until}")]
    BackdropCooldown { until: Millis },
    #[error("a chat backdrop needs STAR")]
    BackdropStarRequired,
    #[error("image uploads are paused")]
    MediaUploadsPaused,
    #[error("some media is missing")]
    MediaMissing { ids: Vec<Uuid> },
    #[error("the request is invalid")]
    Invalid,
    #[error("not found")]
    NotFound,
    #[error("the server failed")]
    Internal,
    #[error("no tier reached the server")]
    Offline,
    #[error("chat is not ready")]
    NotReady,
    #[error("the local store failed")]
    Store,
    #[error("the keychain failed")]
    Keychain,
    #[error("the user denied keychain access")]
    KeychainDenied,
    #[error("a key or ciphertext did not open")]
    Crypto,
    #[error("the answer is malformed")]
    Protocol,
}

impl ChatError {
    pub fn from_server(body: &Value) -> Self {
        let code = body
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or_default();
        let unsigned = |field: &str| body.get(field).and_then(Value::as_u64).unwrap_or_default();
        let signed = |field: &str| body.get(field).and_then(Value::as_i64).unwrap_or_default();
        match code.strip_prefix("chat_").unwrap_or_default() {
            "not_member" => Self::NotMember,
            "epoch_stale" => Self::EpochStale,
            "muted" => Self::Muted {
                until: signed("until"),
            },
            "slow_mode" => Self::SlowMode {
                retry_ms: unsigned("retry_ms"),
            },
            "unavailable" => Self::Unavailable,
            "request_limit" => Self::RequestLimit,
            "device_cap" => Self::DeviceCap,
            "send_limited" => Self::SendLimited,
            "read_limited" => Self::ReadLimited,
            "busy" => Self::Busy {
                retry_ms: unsigned("retry_ms"),
            },
            "clock" => Self::Clock {
                server_now: signed("server_now"),
            },
            "pow_required" => pow_required(body),
            "replay" => Self::Replay,
            "device_revoked" => Self::DeviceRevoked,
            "relogin_required" => Self::ReloginRequired,
            "session_bound_other" => Self::SessionBoundOther,
            "too_young" => Self::TooYoung,
            "disabled" => Self::Disabled,
            "send_paused" => Self::SendPaused,
            "quota_exceeded" => Self::QuotaExceeded {
                used: unsigned("used"),
                quota: unsigned("quota"),
            },
            "media_star_required" => Self::MediaStarRequired,
            "room_star_required" => Self::RoomStarRequired,
            "backdrop_cooldown" => Self::BackdropCooldown {
                until: signed("until"),
            },
            "backdrop_star_required" => Self::BackdropStarRequired,
            "media_uploads_paused" => Self::MediaUploadsPaused,
            "media_missing" => Self::MediaMissing {
                ids: uuids(body.get("ids")),
            },
            "invalid" => Self::Invalid,
            "not_found" => Self::NotFound,
            "internal" => Self::Internal,
            _ => Self::Protocol,
        }
    }

    pub fn retry_ms(&self) -> Option<u64> {
        match self {
            Self::SlowMode { retry_ms } | Self::Busy { retry_ms } => Some(*retry_ms),
            _ => None,
        }
    }
}

fn pow_required(body: &Value) -> ChatError {
    let seed = body
        .get("seed")
        .and_then(Value::as_str)
        .and_then(|seed| URL_SAFE_NO_PAD.decode(seed).ok())
        .filter(|seed| seed.len() == 32);
    let effort = body
        .get("effort")
        .and_then(Value::as_u64)
        .and_then(|effort| u32::try_from(effort).ok())
        .filter(|effort| *effort >= 1);
    match (seed, effort) {
        (Some(seed), Some(effort)) => ChatError::PowRequired { seed, effort },
        _ => ChatError::Protocol,
    }
}

fn uuids(value: Option<&Value>) -> Vec<Uuid> {
    value
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(|id| Uuid::parse_str(id).ok())
        .collect()
}

impl From<sc_chat_wire::WireError> for ChatError {
    fn from(error: sc_chat_wire::WireError) -> Self {
        match error {
            sc_chat_wire::WireError::TooLarge => Self::Invalid,
            sc_chat_wire::WireError::Decode | sc_chat_wire::WireError::Envelope => Self::Protocol,
            _ => Self::Crypto,
        }
    }
}

impl From<rusqlite::Error> for ChatError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Store
    }
}

impl From<TransportError> for ChatError {
    fn from(error: TransportError) -> Self {
        match error {
            TransportError::Cancelled => Self::NotReady,
            TransportError::Timeout | TransportError::Unreachable | TransportError::Other(_) => {
                Self::Offline
            }
        }
    }
}
