use std::sync::{Arc, PoisonError};

use serde::Deserialize;
use serde_json::Value;

use crate::platform::RecognizeNetError;
use crate::types::{
    RecognizeClientEvent, RecognizeClientMatch, RecognizeClientPhase, RecognizeTransportResponse,
};

use super::Shared;

pub(crate) const MAX_ATTEMPTS: u8 = 3;

#[derive(Deserialize)]
struct WireAnswer {
    status: String,
    #[serde(default)]
    retry_after_ms: Option<u32>,
    #[serde(default, rename = "match", alias = "result")]
    matched: Option<Value>,
}

pub(crate) fn handle_outcome(
    shared: &Arc<Shared>,
    generation: u64,
    attempt: u8,
    outcome: Result<RecognizeTransportResponse, RecognizeNetError>,
    audio_ms: u32,
    next_attempt: &mut u8,
    next_probe_ms: &mut u32,
) -> bool {
    if !is_current(shared, generation) {
        return true;
    }
    let resp = match outcome {
        Ok(resp) => resp,
        Err(err) => {
            if attempt >= MAX_ATTEMPTS {
                finish_error(shared, generation, "network_error", err.to_string());
                return true;
            }
            return advance(
                shared,
                generation,
                attempt,
                None,
                audio_ms,
                next_attempt,
                next_probe_ms,
            );
        }
    };

    if resp.status == 429 {
        finish_error(
            shared,
            generation,
            "rate_limited",
            "rate limited".to_string(),
        );
        return true;
    }
    if resp.status == 401 {
        finish_error(
            shared,
            generation,
            "unauthorized",
            "unauthorized".to_string(),
        );
        return true;
    }
    if !(200..300).contains(&resp.status) {
        if attempt >= MAX_ATTEMPTS {
            finish_error(
                shared,
                generation,
                "http_error",
                format!("status {}", resp.status),
            );
            return true;
        }
        return advance(
            shared,
            generation,
            attempt,
            None,
            audio_ms,
            next_attempt,
            next_probe_ms,
        );
    }

    let Ok(wire) = serde_json::from_str::<WireAnswer>(&resp.body) else {
        finish_error(
            shared,
            generation,
            "bad_response",
            "invalid json response".to_string(),
        );
        return true;
    };

    match wire.status.as_str() {
        "matched" => match wire.matched {
            Some(raw) => {
                let parsed = parse_match(&raw);
                let json_str = serde_json::to_string(&raw).ok();
                finish_matched(shared, generation, parsed, json_str);
                true
            }
            None => {
                finish_simple(shared, generation, RecognizeClientPhase::NoMatch);
                true
            }
        },
        "retry" => advance(
            shared,
            generation,
            attempt,
            wire.retry_after_ms,
            audio_ms,
            next_attempt,
            next_probe_ms,
        ),
        _ => {
            if wire.retry_after_ms.is_some() && attempt < MAX_ATTEMPTS {
                advance(
                    shared,
                    generation,
                    attempt,
                    wire.retry_after_ms,
                    audio_ms,
                    next_attempt,
                    next_probe_ms,
                )
            } else {
                finish_simple(shared, generation, RecognizeClientPhase::NoMatch);
                true
            }
        }
    }
}

pub(crate) fn is_current(shared: &Shared, generation: u64) -> bool {
    shared
        .active
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .generation
        == generation
}

pub(crate) fn update_elapsed(shared: &Shared, generation: u64, elapsed_ms: u32) {
    if !is_current(shared, generation) {
        return;
    }
    let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
    if matches!(
        st.phase,
        RecognizeClientPhase::Listening | RecognizeClientPhase::Matching
    ) && st.elapsed_ms != elapsed_ms
    {
        st.elapsed_ms = elapsed_ms;
        let snap = st.clone();
        drop(st);
        shared
            .listener
            .on_event(RecognizeClientEvent::State { state: snap });
    }
}

pub(crate) fn finish_simple(shared: &Shared, generation: u64, phase: RecognizeClientPhase) {
    if !clear_active(shared, generation) {
        return;
    }
    let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
    st.phase = phase;
    st.matched = None;
    st.match_json = None;
    st.error_code = None;
    st.error_message = None;
    let snap = st.clone();
    drop(st);
    shared
        .listener
        .on_event(RecognizeClientEvent::State { state: snap });
}

fn advance(
    shared: &Arc<Shared>,
    generation: u64,
    attempt: u8,
    retry_after_ms: Option<u32>,
    audio_ms: u32,
    next_attempt: &mut u8,
    next_probe_ms: &mut u32,
) -> bool {
    if attempt >= MAX_ATTEMPTS {
        finish_simple(shared, generation, RecognizeClientPhase::NoMatch);
        return true;
    }
    let next = attempt + 1;
    *next_attempt = next;
    let scheduled = shared.schedule[(next - 1) as usize];
    *next_probe_ms = match retry_after_ms {
        Some(delta) => audio_ms.saturating_add(delta.max(250)),
        None => scheduled.max(audio_ms.saturating_add(500)),
    };
    if is_current(shared, generation) {
        let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
        st.phase = RecognizeClientPhase::Listening;
        let snap = st.clone();
        drop(st);
        shared
            .listener
            .on_event(RecognizeClientEvent::State { state: snap });
    }
    false
}

fn parse_match(raw: &Value) -> RecognizeClientMatch {
    let field = |obj: &Value, k: &str| {
        obj.get(k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
    };
    let ext = raw.get("external");
    let track = raw.get("track");
    let track_urn = track.and_then(|t| field(t, "urn"));
    let title = field(raw, "title")
        .or_else(|| ext.and_then(|e| field(e, "title")))
        .or_else(|| track.and_then(|t| field(t, "title")))
        .unwrap_or_default();
    let artist = field(raw, "artist")
        .or_else(|| ext.and_then(|e| field(e, "artist")))
        .or_else(|| {
            track
                .and_then(|t| t.get("user"))
                .and_then(|u| field(u, "username"))
        })
        .unwrap_or_default();
    let album = field(raw, "album").or_else(|| ext.and_then(|e| field(e, "album")));
    let artwork_url = field(raw, "artwork_url")
        .or_else(|| ext.and_then(|e| field(e, "artwork_url")))
        .or_else(|| track.and_then(|t| field(t, "artwork_url")))
        .or_else(|| {
            track
                .and_then(|t| t.get("user"))
                .and_then(|u| field(u, "avatar_url"))
        });
    RecognizeClientMatch {
        title,
        artist,
        album,
        artwork_url,
        track_urn,
        offset_ms: raw
            .get("offset_ms")
            .and_then(Value::as_i64)
            .and_then(|v| i32::try_from(v).ok()),
        source: field(raw, "source").unwrap_or_else(|| "unknown".to_string()),
    }
}

fn finish_matched(
    shared: &Shared,
    generation: u64,
    matched: RecognizeClientMatch,
    match_json: Option<String>,
) {
    if !clear_active(shared, generation) {
        return;
    }
    let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
    st.phase = RecognizeClientPhase::Matched;
    st.matched = Some(matched);
    st.match_json = match_json;
    st.error_code = None;
    st.error_message = None;
    let snap = st.clone();
    drop(st);
    shared
        .listener
        .on_event(RecognizeClientEvent::State { state: snap });
}

fn finish_error(shared: &Shared, generation: u64, code: &str, message: String) {
    if !clear_active(shared, generation) {
        return;
    }
    let mut st = shared.state.lock().unwrap_or_else(PoisonError::into_inner);
    st.phase = RecognizeClientPhase::Error;
    st.matched = None;
    st.match_json = None;
    st.error_code = Some(code.to_string());
    st.error_message = Some(message);
    let snap = st.clone();
    drop(st);
    shared
        .listener
        .on_event(RecognizeClientEvent::State { state: snap });
}

fn clear_active(shared: &Shared, generation: u64) -> bool {
    let mut active = shared.active.lock().unwrap_or_else(PoisonError::into_inner);
    if active.generation != generation {
        return false;
    }
    active.task = None;
    active.tx = None;
    true
}
