use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::star::StarRig;
use common::star_data::{Sub, base, gone, no_offer, offer_json, ok};
use common::{START_SECS, route};
use sc_app::Change;
use sc_pay::{OFFER_KEY, PayOfferSlice, SUBSCRIPTION_KEY};

#[tokio::test]
async fn pay_heartbeat_skips_republishes_while_not_drawing_and_catches_up_on_show() {
    let dir = tempfile::tempdir().unwrap();
    let ends_at = START_SECS + 180;
    let rig = StarRig::start(
        dir.path(),
        START_SECS,
        move |hit| {
            let path = route(hit);
            if path == "/api/me/offer" {
                return ok(&offer_json("o1", Some(ends_at)));
            }
            if path.starts_with("/api/me/offer/") {
                return ok(&no_offer());
            }
            base(path, &Sub::free().json()).unwrap_or_else(|| gone(hit))
        },
        gone,
    )
    .await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.clock.wait_sleeper().await;

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!rig.app.drawing());
    rig.clock.wait_sleeper().await;

    let mut changes = rig.app.store().bus().subscribe();
    let writes = Arc::new(AtomicUsize::new(0));
    let count = writes.clone();
    let task = tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            if let Change::Slice(slice) = change
                && (slice.key.as_ref() == OFFER_KEY || slice.key.as_ref() == SUBSCRIPTION_KEY)
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    rig.clock.advance(60_000);
    tokio::time::sleep(Duration::from_millis(80)).await;
    rig.clock.advance(60_000);
    tokio::time::sleep(Duration::from_millis(80)).await;
    rig.clock.advance(120_000);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    task.abort();

    rig.app.set_surface("app", true);
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_none())
        .await;
}
