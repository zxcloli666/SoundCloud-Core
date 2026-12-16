use sc_api::testing::{endpoints, net};
use sc_api::{Api, ApiError};
use sc_store::Store;
use serde_json::json;

use super::items::*;
use super::*;
use crate::clock::utc_rfc3339;

#[test]
fn utc_rfc3339_formats_epoch_leap_and_known_date() {
    assert_eq!(utc_rfc3339(0), "1970-01-01T00:00:00.000Z");
    assert_eq!(utc_rfc3339(1_709_251_199_999), "2024-02-29T23:59:59.999Z");
    assert_eq!(utc_rfc3339(1_797_338_096_789), "2026-12-15T12:34:56.789Z");
}

#[test]
fn retryable_error_classification() {
    assert!(is_retryable(&ApiError::Status {
        status: 408,
        body: String::new(),
        retry_after: None,
    }));
    assert!(is_retryable(&ApiError::Status {
        status: 429,
        body: String::new(),
        retry_after: None,
    }));
    assert!(is_retryable(&ApiError::Status {
        status: 503,
        body: String::new(),
        retry_after: None,
    }));
    assert!(!is_retryable(&ApiError::Status {
        status: 400,
        body: String::new(),
        retry_after: None,
    }));
    assert!(!is_retryable(&ApiError::Status {
        status: 401,
        body: String::new(),
        retry_after: None,
    }));
    assert!(!is_retryable(&ApiError::Status {
        status: 422,
        body: String::new(),
        retry_after: None,
    }));
    assert!(!is_retryable(&ApiError::Decode("bad json".into())));
}

#[test]
fn backoff_doubles_and_caps_at_fifteen_minutes() {
    assert_eq!(backoff_ms(1, None), 5_000);
    assert_eq!(backoff_ms(2, None), 10_000);
    assert_eq!(backoff_ms(3, None), 20_000);
    assert_eq!(backoff_ms(20, None), 900_000);
    assert_eq!(backoff_ms(1, Some(30)), 30_000);
    assert_eq!(backoff_ms(1, Some(3600)), 900_000);
}

#[test]
fn prune_and_cap_drops_expired_and_oldest_over_limit() {
    let now = 20 * 24 * 60 * 60 * 1000_u64;
    let mut items = vec![TelemetryItem::Event {
        body: json!({ "n": "expired" }),
        created_at_ms: now - TTL_MS - 1,
        attempts: 1,
        next_retry_ms: now,
    }];
    for i in 0..=MAX_ENTRIES {
        items.push(TelemetryItem::Event {
            body: json!({ "n": i }),
            created_at_ms: now - 1000,
            attempts: 1,
            next_retry_ms: now,
        });
    }
    prune_and_cap(&mut items, now);
    assert_eq!(items.len(), MAX_ENTRIES);
    assert_eq!(
        items.first(),
        Some(&TelemetryItem::Event {
            body: json!({ "n": 1 }),
            created_at_ms: now - 1000,
            attempts: 1,
            next_retry_ms: now,
        })
    );
}

#[tokio::test]
async fn queue_coalesces_listened_and_attaches_to_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let api = Api::new(
        net(dir.path()),
        endpoints(
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
        ),
    );
    let queue = TelemetryQueue::open(&store, api).unwrap();
    queue.enqueue_history(
        "local-1".into(),
        json!({ "scTrackId": "soundcloud:tracks:1" }),
    );
    queue.attach_listened("local-1", 12_000);
    queue.attach_listened("local-1", 8_000);
    queue.enqueue_listened("h5".into(), 5_000);
    queue.enqueue_listened("h5".into(), 9_000);

    let items = queue.doc.read(|doc| doc.items.clone());
    assert_eq!(items.len(), 2);
    match &items[0] {
        TelemetryItem::History {
            local_id,
            listened_ms,
            ..
        } => {
            assert_eq!(local_id, "local-1");
            assert_eq!(*listened_ms, Some(12_000));
        }
        other => panic!("unexpected {other:?}"),
    }
    match &items[1] {
        TelemetryItem::Listened {
            history_id,
            listened_ms,
            ..
        } => {
            assert_eq!(history_id, "h5");
            assert_eq!(*listened_ms, 9_000);
        }
        other => panic!("unexpected {other:?}"),
    }
}
