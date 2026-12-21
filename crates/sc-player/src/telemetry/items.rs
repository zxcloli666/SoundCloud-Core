use sc_api::ApiError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const DOC_NAME: &str = "play-telemetry-queue";
pub(super) const DOC_VERSION: u32 = 1;
pub(super) const MAX_ENTRIES: usize = 200;
pub(super) const TTL_MS: u64 = 14 * 24 * 60 * 60 * 1000;
pub(super) const BASE_BACKOFF_MS: u64 = 5_000;
const MAX_BACKOFF_MS: u64 = 15 * 60 * 1000;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct TelemetryDoc {
    pub items: Vec<TelemetryItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum TelemetryItem {
    History {
        local_id: String,
        body: Value,
        listened_ms: Option<u64>,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
    Listened {
        history_id: String,
        listened_ms: u64,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
    Event {
        body: Value,
        created_at_ms: u64,
        attempts: u32,
        next_retry_ms: u64,
    },
}

impl TelemetryItem {
    pub(super) fn created_at_ms(&self) -> u64 {
        match self {
            Self::History { created_at_ms, .. }
            | Self::Listened { created_at_ms, .. }
            | Self::Event { created_at_ms, .. } => *created_at_ms,
        }
    }

    pub(super) fn next_retry_ms(&self) -> u64 {
        match self {
            Self::History { next_retry_ms, .. }
            | Self::Listened { next_retry_ms, .. }
            | Self::Event { next_retry_ms, .. } => *next_retry_ms,
        }
    }

    pub(super) fn set_next_retry_ms(&mut self, at: u64) {
        match self {
            Self::History { next_retry_ms, .. }
            | Self::Listened { next_retry_ms, .. }
            | Self::Event { next_retry_ms, .. } => *next_retry_ms = at,
        }
    }

    pub(super) fn bump_attempt(&mut self, now: u64, retry_after_secs: Option<u64>, base_ms: u64) {
        let attempts = match self {
            Self::History { attempts, .. }
            | Self::Listened { attempts, .. }
            | Self::Event { attempts, .. } => {
                *attempts = attempts.saturating_add(1);
                *attempts
            }
        };
        let delay = backoff_ms_from(base_ms, attempts, retry_after_secs);
        self.set_next_retry_ms(now.saturating_add(delay));
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct HistoryRow {
    pub(super) id: Option<String>,
}

pub(crate) fn is_retryable(error: &ApiError) -> bool {
    match error {
        ApiError::Net { .. } => true,
        ApiError::Status { status, .. } => {
            *status == 408 || *status == 429 || (500..600).contains(status)
        }
        ApiError::Decode(_) => false,
    }
}

#[cfg(test)]
pub(super) fn backoff_ms(attempts: u32, retry_after_secs: Option<u64>) -> u64 {
    backoff_ms_from(BASE_BACKOFF_MS, attempts, retry_after_secs)
}

pub(super) fn backoff_ms_from(base_ms: u64, attempts: u32, retry_after_secs: Option<u64>) -> u64 {
    let shift = attempts.saturating_sub(1).min(10);
    let exp = base_ms.saturating_mul(1u64 << shift).min(MAX_BACKOFF_MS);
    let header = retry_after_secs
        .map(|secs| secs.saturating_mul(1000).min(MAX_BACKOFF_MS))
        .unwrap_or(0);
    exp.max(header)
}

pub(super) fn prune_and_cap(items: &mut Vec<TelemetryItem>, now: u64) {
    items.retain(|item| now.saturating_sub(item.created_at_ms()) <= TTL_MS);
    if items.len() > MAX_ENTRIES {
        let drop_count = items.len() - MAX_ENTRIES;
        items.drain(..drop_count);
    }
}
