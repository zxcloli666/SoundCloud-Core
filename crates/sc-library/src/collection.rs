use serde::Deserialize;

use crate::view::{CollectionInfo, CollectionState, Delivery, SyncWait};
use crate::wait::{long_at, parse_ms, wait_kind};

const UNOBSERVED: [&str; 3] = ["unhydrated", "legacy_review", "retry_wait"];
pub(crate) const STALLED_QUEUE_MS: u64 = 15 * 60_000;

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case", default)]
pub(crate) struct CollectionSync {
    pub status: String,
    #[serde(alias = "conflictCode")]
    pub conflict_code: Option<String>,
    #[serde(alias = "lastCompletedAt")]
    pub last_completed_at: Option<String>,
    #[serde(alias = "retryAfterSeconds")]
    pub retry_after_seconds: Option<f64>,
    #[serde(alias = "queuedSince")]
    pub queued_since: Option<String>,
    #[serde(alias = "errorCode")]
    pub error_code: Option<String>,
    pub wait: Option<SyncWait>,
    #[serde(alias = "syncedItems")]
    pub synced_items: Option<u64>,
    #[serde(alias = "pendingOperations")]
    pub pending_operations: Option<u64>,
    #[serde(alias = "lastOperationSequence")]
    pub last_operation_sequence: Option<u64>,
    #[serde(alias = "projectionTrackCount")]
    pub projection_track_count: Option<u64>,
}

impl CollectionSync {
    pub fn waiting(&self) -> bool {
        if self.error_code.is_some() {
            return false;
        }
        if self.status == "conflict" {
            return self.conflict_code.as_deref() == Some("catalog_incomplete");
        }
        self.status == "refreshing" || UNOBSERVED.contains(&self.status.as_str())
    }

    pub fn partial(&self) -> bool {
        if self.error_code.is_some() {
            return false;
        }
        if UNOBSERVED.contains(&self.status.as_str()) {
            return true;
        }
        self.status == "refreshing" && self.last_completed_at.is_none()
    }

    pub fn retry_after_ms(&self) -> u64 {
        self.retry_after_seconds
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
            .map_or(0, |seconds| (seconds * 1000.0) as u64)
    }

    pub fn stalled_from(&self) -> Option<u64> {
        let queued = parse_ms(self.queued_since.as_deref()?)?;
        Some(queued + STALLED_QUEUE_MS)
    }

    pub fn delivery(&self) -> Option<Delivery> {
        if self.pending_operations.unwrap_or_default() == 0 {
            return None;
        }
        if self.status == "auth_required" {
            return Some(Delivery::Blocked);
        }
        if matches!(self.error_code.as_deref(), Some("not_found" | "forbidden")) {
            return None;
        }
        Some(Delivery::Sending)
    }

    pub fn moved(&self, other: &CollectionSync) -> bool {
        self.status != other.status
            || self.conflict_code != other.conflict_code
            || self.last_completed_at != other.last_completed_at
            || self.error_code != other.error_code
            || self.synced_items != other.synced_items
            || self.wait.as_ref().map(|wait| wait.lane) != other.wait.as_ref().map(|wait| wait.lane)
    }
}

pub(crate) fn state_of(sync: &CollectionSync, partial: bool, stalled: bool) -> CollectionState {
    if sync.error_code.is_some() {
        CollectionState::Refused
    } else if !partial {
        CollectionState::Complete
    } else if stalled {
        CollectionState::Stalled
    } else {
        CollectionState::Syncing
    }
}

pub(crate) fn info(
    sync: &CollectionSync,
    state: CollectionState,
    failed: bool,
    updated_at: u64,
    waiting_since: Option<u64>,
) -> CollectionInfo {
    let waiting = wait_kind(failed, state);
    CollectionInfo {
        state,
        waiting,
        error_code: sync.error_code.clone(),
        queued_since: sync.queued_since.clone(),
        waiting_since,
        long_at: waiting
            .zip(waiting_since)
            .map(|(kind, since)| long_at(kind, since)),
        retry_at: updated_at + sync.retry_after_ms(),
        wait: sync.wait.clone(),
        wait_at: updated_at,
        synced_items: sync.synced_items,
        delivery: sync.delivery(),
        unreadable: sync.error_code.is_none()
            && (sync.status == "auth_required"
                || sync.conflict_code.as_deref() == Some("remote_not_found")),
        track_count: sync
            .last_operation_sequence
            .filter(|sequence| *sequence > 0)
            .map(|_| sync.projection_track_count.unwrap_or_default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sync(status: &str) -> CollectionSync {
        CollectionSync {
            status: status.to_string(),
            ..CollectionSync::default()
        }
    }

    #[test]
    fn refreshing_and_unobserved_lists_wait() {
        assert!(sync("refreshing").waiting());
        assert!(sync("unhydrated").waiting());
        assert!(!sync("ready").waiting());
        let mut conflict = sync("conflict");
        assert!(!conflict.waiting());
        conflict.conflict_code = Some("catalog_incomplete".into());
        assert!(conflict.waiting());
        let mut refused = sync("refreshing");
        refused.error_code = Some("unavailable".into());
        assert!(!refused.waiting());
    }

    #[test]
    fn a_refresh_is_partial_only_before_the_first_completion() {
        assert!(sync("refreshing").partial());
        let mut done = sync("refreshing");
        done.last_completed_at = Some("2026-11-11T11:00:00Z".into());
        assert!(!done.partial());
        assert!(sync("retry_wait").partial());
    }

    #[test]
    fn only_pending_playlist_edits_are_delivered() {
        let mut edits = sync("ready");
        assert_eq!(edits.delivery(), None);
        edits.pending_operations = Some(2);
        assert_eq!(edits.delivery(), Some(Delivery::Sending));
        edits.error_code = Some("forbidden".into());
        assert_eq!(edits.delivery(), None);
        let mut blocked = sync("auth_required");
        blocked.pending_operations = Some(1);
        assert_eq!(blocked.delivery(), Some(Delivery::Blocked));
    }

    #[test]
    fn the_state_prefers_refusal_then_completion() {
        let mut refused = sync("refreshing");
        refused.error_code = Some("unavailable".into());
        assert_eq!(state_of(&refused, true, true), CollectionState::Refused);
        assert_eq!(
            state_of(&sync("ready"), false, true),
            CollectionState::Complete
        );
        assert_eq!(
            state_of(&sync("refreshing"), true, true),
            CollectionState::Stalled
        );
        assert_eq!(
            state_of(&sync("refreshing"), true, false),
            CollectionState::Syncing
        );
    }
}
