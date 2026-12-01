use sc_chat::channel::InnerAnswer;
use sc_chat::{ChatError, ChatResult, Millis};
use serde::de::DeserializeOwned;
use serde_json::Value;

const RETRY_DEFAULT_MS: u64 = 1_000;

pub(crate) fn decode<T: DeserializeOwned>(answer: &InnerAnswer) -> ChatResult<T> {
    if !succeeded(answer) {
        return Err(rejection(answer));
    }
    serde_json::from_slice(&answer.body).map_err(|_| ChatError::Protocol)
}

pub(crate) fn pow_ticket(answer: &InnerAnswer) -> Option<(Vec<u8>, u32)> {
    if succeeded(answer) {
        return None;
    }
    match rejection(answer) {
        ChatError::PowRequired { seed, effort } => Some((seed, effort)),
        _ => None,
    }
}

pub(crate) fn server_now(answer: &InnerAnswer) -> Option<Millis> {
    if succeeded(answer) {
        return None;
    }
    match rejection(answer) {
        ChatError::Clock { server_now } if server_now > 0 => Some(server_now),
        _ => None,
    }
}

fn succeeded(answer: &InnerAnswer) -> bool {
    (200..300).contains(&answer.status)
}

fn rejection(answer: &InnerAnswer) -> ChatError {
    let body: Value = serde_json::from_slice(&answer.body).unwrap_or(Value::Null);
    let from_chat = body
        .get("error")
        .and_then(Value::as_str)
        .is_some_and(|code| code.starts_with("chat_"));
    if from_chat {
        return ChatError::from_server(&body);
    }
    match answer.status {
        429 | 503 => ChatError::Busy {
            retry_ms: retry_after_ms(answer),
        },
        404 => ChatError::NotFound,
        400..=499 => ChatError::Invalid,
        _ => ChatError::Internal,
    }
}

fn retry_after_ms(answer: &InnerAnswer) -> u64 {
    answer
        .header("retry-after")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .map_or(RETRY_DEFAULT_MS, |seconds| seconds.saturating_mul(1_000))
}
