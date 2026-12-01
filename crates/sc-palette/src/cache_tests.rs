use crate::cache::{Flight, SlotCache, wait};

#[test]
fn lru_evicts_oldest_and_refreshes_on_hit() {
    let cache = SlotCache::new(3);
    for (k, v) in [("a", 1u32), ("b", 2), ("c", 3)] {
        match cache.begin(k) {
            Flight::Leader(guard, _) => guard.finish(Some(v)),
            _ => panic!("expected leader for {k}"),
        }
    }
    assert!(matches!(cache.begin("a"), Flight::Hit(1)));
    match cache.begin("d") {
        Flight::Leader(guard, _) => guard.finish(Some(4)),
        _ => panic!("expected leader for d"),
    }
    assert!(matches!(cache.begin("a"), Flight::Hit(1)));
    assert!(matches!(cache.begin("c"), Flight::Hit(3)));
    assert!(matches!(cache.begin("d"), Flight::Hit(4)));
    assert!(matches!(cache.begin("b"), Flight::Leader(_, _)));
}

#[test]
fn failed_compute_is_not_cached_in_lru() {
    let cache: SlotCache<u32> = SlotCache::new(4);
    match cache.begin("missing") {
        Flight::Leader(guard, _) => guard.finish(None),
        _ => panic!("expected leader"),
    }
    assert!(matches!(cache.begin("missing"), Flight::Leader(_, _)));
}

#[tokio::test]
async fn concurrent_callers_join_one_inflight_compute() {
    let cache: SlotCache<u32> = SlotCache::new(4);
    let (guard, rx1) = match cache.begin("same") {
        Flight::Leader(guard, rx) => (guard, rx),
        _ => panic!("expected leader"),
    };
    let rx2 = match cache.begin("same") {
        Flight::Join(rx) => rx,
        _ => panic!("expected join"),
    };
    guard.finish(Some(42));
    assert_eq!(wait(rx1).await, Some(42));
    assert_eq!(wait(rx2).await, Some(42));
    assert!(matches!(cache.begin("same"), Flight::Hit(42)));
}
