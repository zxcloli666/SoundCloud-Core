use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::star::{DAY, DEC_15, StarRig, wait_count};
use common::star_data::{Sub, World, base, gone, no_offer, offer_json, ok, renewal};
use common::{START_SECS, route};
use sc_api::testing::{Gate, Hit, Reply};
use sc_pay::{
    MOMENT_KEY, OFFER_KEY, PayMoment, PayMomentView, PayOfferSlice, PaySubscriptionView,
    SUBSCRIPTION_KEY,
};
use serde_json::json;

const OFFER: &str = "/api/me/offer";

#[tokio::test]
async fn offer_fetches_are_single_flight_and_a_dismiss_beats_a_late_response() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let held = gate.clone();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    let pay = move |hit: &Hit| {
        let path = route(hit);
        if path == OFFER {
            let reply = ok(&offer_json("o1", Some(START_SECS + 86_400)));
            return if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                reply
            } else {
                reply.until(&held)
            };
        }
        if path.ends_with("/dismiss") {
            return ok(&no_offer());
        }
        base(path, &Sub::free().json()).unwrap_or_else(|| gone(hit))
    };
    let rig = StarRig::start(dir.path(), START_SECS, pay, gone).await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;

    let app = rig.app.clone();
    let late = tokio::spawn(async move { app.dispatch("pay.refresh_offer", json!(null)).await });
    wait_count(&rig.pay_server, OFFER, 2).await;
    rig.call("pay.refresh_offer", json!(null)).await;
    assert_eq!(rig.pay_server.count(OFFER), 2);

    rig.call("pay.offer_dismiss", json!({ "id": "o1" })).await;
    gate.open();
    late.await.unwrap().unwrap();
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
}

#[tokio::test]
async fn the_newest_subscription_response_wins() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Gate::closed();
    let held = gate.clone();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = asked.clone();
    let pay = move |hit: &Hit| {
        let path = route(hit);
        if path == "/api/me/subscription" {
            return match counter.fetch_add(1, Ordering::SeqCst) {
                0 => ok(&Sub::free().json()),
                1 => ok(&Sub::free().json()).until(&held),
                _ => ok(&Sub::star(START_SECS + 20 * DAY, None).json()),
            };
        }
        if path == OFFER {
            return ok(&no_offer());
        }
        base(path, &Sub::free().json()).unwrap_or_else(|| gone(hit))
    };
    let rig = StarRig::start(dir.path(), START_SECS, pay, gone).await;
    rig.sign_in().await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && !v.loading)
        .await;

    let app = rig.app.clone();
    let old =
        tokio::spawn(async move { app.dispatch("pay.refresh_subscription", json!(null)).await });
    wait_count(&rig.pay_server, "/api/me/subscription", 2).await;
    rig.call("pay.refresh_subscription", json!(null)).await;
    assert!(rig.slice::<PaySubscriptionView>(SUBSCRIPTION_KEY).premium);
    gate.open();
    old.await.unwrap().unwrap();
    assert!(rig.slice::<PaySubscriptionView>(SUBSCRIPTION_KEY).premium);
}

#[tokio::test]
async fn failed_plans_are_retried_only_after_a_pause() {
    let dir = tempfile::tempdir().unwrap();
    let sub = Sub::star(START_SECS + 2 * DAY, None).json();
    let pay = move |hit: &Hit| {
        let path = route(hit);
        match path {
            "/api/plans" => Reply::json(500, r#"{"message":"down"}"#),
            "/api/me/subscription" => ok(&sub),
            _ => base(path, &sub).unwrap_or_else(|| gone(hit)),
        }
    };
    let rig = StarRig::start(dir.path(), START_SECS, pay, gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    wait_count(&rig.pay_server, "/api/plans", 1).await;
    for _ in 0..3 {
        rig.clock.wait_sleeper().await;
        rig.clock.advance(60_000);
        rig.settle().await;
    }
    assert_eq!(rig.pay_server.count("/api/plans"), 1);
    for _ in 0..5 {
        rig.clock.wait_sleeper().await;
        rig.clock.advance(60_000);
        rig.settle().await;
    }
    wait_count(&rig.pay_server, "/api/plans", 2).await;
}

#[tokio::test]
async fn the_reminder_mark_is_written_once_and_ticks_leave_the_file_alone() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::star(START_SECS + 2 * DAY, None));
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    let file = dir.path().join("data/star-moments.json");
    let written = || std::fs::metadata(&file).and_then(|m| m.modified()).ok();
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while written().is_none() {
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
    })
    .await
    .unwrap();
    let first = written();
    for _ in 0..3 {
        rig.clock.wait_sleeper().await;
        rig.clock.advance(60_000);
        rig.settle().await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    assert_eq!(rig.alerts.all().len(), 1);
    assert_eq!(written(), first);
}

#[tokio::test]
async fn the_year_recap_is_not_asked_while_another_nudge_is_shown() {
    let dir = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::star(DEC_15 + 2 * DAY, None));
    let rig = StarRig::start(dir.path(), DEC_15, world.handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    let moment = rig
        .wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await
        .moment;
    assert!(matches!(moment, Some(PayMoment::Expiry { .. })));
    rig.settle().await;
    assert_eq!(rig.catalog_server.count("/history/stats"), 0);
}

#[tokio::test]
async fn a_pushed_timezone_rewrites_the_dates_in_the_status_line() {
    let dir = tempfile::tempdir().unwrap();
    let mut sub = Sub::star(START_SECS + 5 * DAY, None);
    sub.renews = true;
    sub.renewal = renewal(START_SECS + 5 * DAY, false);
    let rig = StarRig::start(dir.path(), START_SECS, World::new(&sub).handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    let line = |v: &PaySubscriptionView| v.line.as_ref().and_then(|l| l.args.get("date").cloned());
    let before = rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && line(v).is_some())
        .await;
    rig.call("pay.set_tz_offset", json!({ "minutes": -1_000 }))
        .await;
    let after: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert_ne!(line(&before), line(&after));
    let version = rig.version(SUBSCRIPTION_KEY);
    rig.call("pay.set_tz_offset", json!({ "minutes": -1_000 }))
        .await;
    assert_eq!(rig.version(SUBSCRIPTION_KEY), version);
}
