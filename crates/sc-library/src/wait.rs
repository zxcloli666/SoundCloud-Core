use std::collections::HashMap;

use chrono::DateTime;

use crate::view::{CollectionState, WaitKind};

pub(crate) const LONG_WAIT_MS: u64 = 4_000;

pub(crate) fn anchor(
    anchors: &mut HashMap<String, u64>,
    scope: &str,
    state: Option<CollectionState>,
    queued_since: Option<&str>,
    now: u64,
) -> Option<u64> {
    if state == Some(CollectionState::Complete) {
        anchors.remove(scope);
    }
    if let Some(queued) = queued_since.and_then(parse_ms) {
        return Some(queued);
    }
    if !matches!(
        state,
        Some(CollectionState::Syncing | CollectionState::Stalled)
    ) {
        return None;
    }
    Some(*anchors.entry(scope.to_string()).or_insert(now))
}

pub(crate) fn wait_kind(failed: bool, state: CollectionState) -> Option<WaitKind> {
    match state {
        _ if failed => None,
        CollectionState::Syncing => Some(WaitKind::Syncing),
        CollectionState::Stalled => Some(WaitKind::Stalled),
        CollectionState::Complete | CollectionState::Refused => None,
    }
}

pub(crate) fn long_at(kind: WaitKind, since: u64) -> u64 {
    match kind {
        WaitKind::Stalled => 0,
        WaitKind::Syncing => since + LONG_WAIT_MS,
    }
}

pub(crate) fn parse_ms(text: &str) -> Option<u64> {
    let at = DateTime::parse_from_rfc3339(text).ok()?;
    u64::try_from(at.timestamp_millis()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_794_398_400_000;

    fn left(kind: WaitKind, since: u64, now: u64) -> u64 {
        long_at(kind, since).saturating_sub(now)
    }

    #[test]
    fn a_fresh_wait_stays_calm_until_the_threshold() {
        assert_eq!(left(WaitKind::Syncing, NOW, NOW), LONG_WAIT_MS);
        assert_eq!(
            left(WaitKind::Syncing, NOW - 1_500, NOW),
            LONG_WAIT_MS - 1_500
        );
        assert_eq!(
            left(WaitKind::Syncing, NOW + 60_000, NOW),
            LONG_WAIT_MS + 60_000
        );
        assert_eq!(left(WaitKind::Syncing, NOW - LONG_WAIT_MS, NOW), 0);
        assert_eq!(left(WaitKind::Syncing, NOW - 14 * 60_000, NOW), 0);
    }

    #[test]
    fn a_stalled_queue_is_long_at_once() {
        assert_eq!(left(WaitKind::Stalled, NOW, NOW), 0);
        assert_eq!(left(WaitKind::Stalled, NOW + 60_000, NOW), 0);
    }

    #[test]
    fn only_syncing_and_stalled_queries_wait() {
        assert_eq!(
            wait_kind(false, CollectionState::Syncing),
            Some(WaitKind::Syncing)
        );
        assert_eq!(
            wait_kind(false, CollectionState::Stalled),
            Some(WaitKind::Stalled)
        );
        assert_eq!(wait_kind(false, CollectionState::Complete), None);
        assert_eq!(wait_kind(false, CollectionState::Refused), None);
        assert_eq!(wait_kind(true, CollectionState::Syncing), None);
    }

    #[test]
    fn queued_since_is_the_anchor_when_the_server_gives_it() {
        let mut anchors = HashMap::new();
        let queued = "2026-11-11T11:46:00Z";
        assert_eq!(
            anchor(
                &mut anchors,
                "a",
                Some(CollectionState::Syncing),
                Some(queued),
                NOW
            ),
            parse_ms(queued)
        );
        assert_eq!(parse_ms(queued), Some(NOW - 14 * 60_000));
    }

    #[test]
    fn without_queued_since_the_first_sighting_holds_until_the_scope_completes() {
        let mut anchors = HashMap::new();
        let mut at = |state, now| anchor(&mut anchors, "b", state, None, now);
        assert_eq!(at(Some(CollectionState::Syncing), NOW), Some(NOW));
        assert_eq!(at(Some(CollectionState::Stalled), NOW + 30_000), Some(NOW));
        assert_eq!(at(None, NOW + 60_000), None);
        assert_eq!(at(Some(CollectionState::Syncing), NOW + 90_000), Some(NOW));
        assert_eq!(at(Some(CollectionState::Complete), NOW + 120_000), None);
        assert_eq!(
            at(Some(CollectionState::Syncing), NOW + 150_000),
            Some(NOW + 150_000)
        );
    }
}
