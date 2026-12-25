use std::time::{SystemTime, UNIX_EPOCH};

use uuid::Uuid;

use crate::model::{RecognizeHistory, RecognizeHistoryItem, RecognizeMatch};
use crate::ports::CaptureSource;

pub const HISTORY_LIMIT: usize = 100;
pub const DEDUP_WINDOW_MS: i64 = 5 * 60 * 1000;

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn record_match(
    history: &mut RecognizeHistory,
    source: CaptureSource,
    result: RecognizeMatch,
    timestamp_ms: i64,
) -> String {
    if let Some(pos) = history
        .items
        .iter()
        .position(|item| is_recent_duplicate(item, &result, timestamp_ms))
    {
        let mut existing = history.items.remove(pos);
        existing.recognized_at_ms = timestamp_ms;
        existing.capture_source = source;
        existing.result = result;
        let id = existing.id.clone();
        history.items.insert(0, existing);
        history.items.truncate(HISTORY_LIMIT);
        return id;
    }

    let id = Uuid::new_v4().to_string();
    history.items.insert(
        0,
        RecognizeHistoryItem {
            id: id.clone(),
            recognized_at_ms: timestamp_ms,
            capture_source: source,
            result,
        },
    );
    history.items.truncate(HISTORY_LIMIT);
    id
}

pub(crate) fn remove_item(history: &mut RecognizeHistory, id: &str) -> bool {
    let before = history.items.len();
    history.items.retain(|item| item.id != id);
    history.items.len() != before
}

pub(crate) fn clear_items(history: &mut RecognizeHistory) -> bool {
    if history.items.is_empty() {
        return false;
    }
    history.items.clear();
    true
}

fn is_recent_duplicate(
    existing: &RecognizeHistoryItem,
    incoming: &RecognizeMatch,
    now_ms: i64,
) -> bool {
    let delta = now_ms.saturating_sub(existing.recognized_at_ms).abs();
    if delta > DEDUP_WINDOW_MS {
        return false;
    }
    match (&existing.result.track, &incoming.track) {
        (Some(a), Some(b)) if !a.urn.is_empty() && !b.urn.is_empty() => a.urn == b.urn,
        _ => {
            normalize(&existing.result.title) == normalize(&incoming.title)
                && normalize(&existing.result.artist) == normalize(&incoming.artist)
        }
    }
}

fn normalize(value: &str) -> String {
    value.trim().to_lowercase()
}
