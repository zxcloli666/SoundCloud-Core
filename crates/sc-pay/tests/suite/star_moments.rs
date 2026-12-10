use crate::common;

use common::START_SECS;
use common::star::{DAY, StarRig, wait_count};
use common::star_data::{Sub, World, gone, offer_json, renewal};
use sc_pay::{MOMENT_KEY, PayMoment, PayMomentView, PaySubscriptionView, SUBSCRIPTION_KEY};
use serde_json::json;

const MONTH: i64 = 2_629_800;

async fn moment(rig: &StarRig, check: impl Fn(&Option<PayMoment>) -> bool) -> Option<PayMoment> {
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| check(&v.moment))
        .await
        .moment
}

async fn start(world: &World, premium: bool) -> (tempfile::TempDir, StarRig) {
    let dir = tempfile::tempdir().unwrap();
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.premium
        .store(premium, std::sync::atomic::Ordering::SeqCst);
    rig.sign_in().await;
    (dir, rig)
}

#[tokio::test]
async fn an_ending_pass_shows_the_expiry_nudge_then_tenure_and_comes_back_for_the_last_day() {
    let until = START_SECS + 2 * DAY - 100;
    let world = World::new(&Sub::star(until, Some(START_SECS - 4 * MONTH)));
    let (_dir, rig) = start(&world, true).await;

    let Some(PayMoment::Expiry {
        key,
        days,
        cells,
        trial,
        streak,
        cta,
        left,
        year,
        ..
    }) = moment(&rig, |m| {
        matches!(m, Some(PayMoment::Expiry { year: Some(_), .. }))
    })
    .await
    else {
        panic!("expected the expiry nudge");
    };
    assert_eq!(key, format!("expiry:{until}:3"));
    assert_eq!((days, cells, trial), (2, 3, false));
    assert_eq!(left.count, Some(2));
    let streak = streak.unwrap();
    assert_eq!((streak.months, streak.tier), (4, 1));
    assert_eq!(cta.label.key, "pay.moment_extend");
    let year = year.unwrap();
    assert_eq!(
        (year.plan_id.as_str(), year.percent, year.saved_rub),
        ("m12", 33, 1198)
    );

    rig.call("pay.moment_dismiss", json!({ "key": key })).await;
    let Some(PayMoment::Tenure { key, tenure }) =
        moment(&rig, |m| matches!(m, Some(PayMoment::Tenure { .. }))).await
    else {
        panic!("expected the tenure moment");
    };
    assert_eq!((key.as_str(), tenure.tier), ("tenure:1", 1));
    rig.call("pay.moment_dismiss", json!({ "key": key })).await;
    moment(&rig, Option::is_none).await;

    rig.clock.wait_sleeper().await;
    rig.clock.advance(DAY as u64 * 1_000);
    let Some(PayMoment::Expiry { key, days, .. }) = moment(&rig, |m| {
        matches!(m, Some(PayMoment::Expiry { days: 1, .. }))
    })
    .await
    else {
        panic!("expected the last day nudge");
    };
    assert_eq!((key, days), (format!("expiry:{until}:1"), 1));
}

#[tokio::test]
async fn a_trial_ending_offers_the_pass_without_a_streak() {
    let until = START_SECS + DAY - 100;
    let mut sub = Sub::star(until, Some(START_SECS - 5 * MONTH));
    sub.category = "trial";
    let world = World::new(&sub);
    let (_dir, rig) = start(&world, true).await;
    let Some(PayMoment::Expiry {
        trial, streak, cta, ..
    }) = moment(&rig, |m| matches!(m, Some(PayMoment::Expiry { .. }))).await
    else {
        panic!("expected the expiry nudge");
    };
    assert!(trial);
    assert!(streak.is_none());
    assert_eq!(cta.label.key, "pay.moment_get_star");
}

#[tokio::test]
async fn a_near_charge_shows_once_and_hides_while_the_star_page_is_open() {
    let at = START_SECS + 2 * DAY - 100;
    let mut sub = Sub::star(at, None);
    sub.renewal = renewal(at, false);
    let world = World::new(&sub);
    let (_dir, rig) = start(&world, true).await;
    let Some(PayMoment::Charge {
        key,
        days,
        charge,
        trial,
        date,
        ..
    }) = moment(&rig, |m| matches!(m, Some(PayMoment::Charge { .. }))).await
    else {
        panic!("expected the charge nudge");
    };
    assert_eq!(key, format!("charge:{at}:3"));
    assert_eq!((days, charge.as_str(), trial), (2, "299 ₽", false));
    assert_eq!(date.len(), 10);

    rig.call("pay.open", json!({})).await;
    moment(&rig, Option::is_none).await;
    rig.call("pay.close", json!(null)).await;
    moment(&rig, |m| matches!(m, Some(PayMoment::Charge { .. }))).await;
    rig.call("pay.moment_dismiss", json!({ "key": key })).await;
    moment(&rig, Option::is_none).await;
}

#[tokio::test]
async fn a_trial_charge_is_near_only_on_the_last_day() {
    let at = START_SECS + 2 * DAY;
    let mut sub = Sub::star(at, None);
    sub.renewal = renewal(at, true);
    let world = World::new(&sub);
    let (_dir, rig) = start(&world, true).await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.status.is_some())
        .await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());

    rig.clock.wait_sleeper().await;
    rig.clock.advance(DAY as u64 * 1_000 + 1_000);
    let Some(PayMoment::Charge { trial, days, .. }) =
        moment(&rig, |m| matches!(m, Some(PayMoment::Charge { .. }))).await
    else {
        panic!("expected the charge nudge");
    };
    assert!(trial);
    assert_eq!(days, 1);
}

#[tokio::test]
async fn the_offer_moment_waits_for_a_peak_and_starts_the_offer_once() {
    let world = World::new(&Sub::free());
    *world.offer.lock().unwrap() = offer_json("o1", None);
    *world.started.lock().unwrap() = offer_json("o1", Some(START_SECS + 3 * DAY));
    let (_dir, rig) = start(&world, false).await;
    rig.wait_slice::<sc_pay::PayOfferSlice>(sc_pay::OFFER_KEY, |v| v.offer.is_some())
        .await;
    for n in 1..=7 {
        rig.now.set(common::star::FakeNow {
            track: Some(format!("t{n}")),
            playing: true,
        });
    }
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
    assert_eq!(rig.pay_server.count("/api/me/offer/o1/shown"), 0);

    rig.now.set(common::star::FakeNow {
        track: Some("t8".to_string()),
        playing: true,
    });
    let Some(PayMoment::Offer { offer }) =
        moment(&rig, |m| matches!(m, Some(PayMoment::Offer { .. }))).await
    else {
        panic!("expected the offer moment");
    };
    assert_eq!(offer.id, "o1");
    wait_count(&rig.pay_server, "/api/me/offer/o1/shown", 1).await;
    let Some(PayMoment::Offer { offer }) = moment(
        &rig,
        |m| matches!(m, Some(PayMoment::Offer { offer }) if offer.ends_at.is_some()),
    )
    .await
    else {
        panic!("expected the started offer");
    };
    assert_eq!(offer.ends_at, Some(START_SECS + 3 * DAY));
    rig.settle().await;
    assert_eq!(rig.pay_server.count("/api/me/offer/o1/shown"), 1);

    rig.call("pay.open", json!({})).await;
    moment(&rig, Option::is_none).await;
    rig.call("pay.close", json!(null)).await;
    moment(&rig, |m| matches!(m, Some(PayMoment::Offer { .. }))).await;
    rig.call("pay.offer_dismiss", json!({ "id": "o1" })).await;
    moment(&rig, Option::is_none).await;
    assert_eq!(rig.pay_server.count("/api/me/offer/o1/dismiss"), 1);
}

#[tokio::test]
async fn a_long_session_and_a_superlike_limit_raise_the_peak() {
    let world = World::new(&Sub::free());
    *world.offer.lock().unwrap() = offer_json("o1", Some(START_SECS + 3 * DAY));
    let (_dir, rig) = start(&world, false).await;
    rig.wait_slice::<sc_pay::PayOfferSlice>(sc_pay::OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.now.set(common::star::FakeNow {
        track: Some("a".to_string()),
        playing: true,
    });
    rig.settle().await;
    rig.clock.advance(44 * 60_000);
    rig.now.set(common::star::FakeNow {
        track: Some("a".to_string()),
        playing: false,
    });
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
    rig.now.set(common::star::FakeNow {
        track: Some("a".to_string()),
        playing: true,
    });
    rig.settle().await;
    rig.clock.advance(2 * 60_000);
    rig.now.set(common::star::FakeNow {
        track: Some("a".to_string()),
        playing: false,
    });
    moment(&rig, |m| matches!(m, Some(PayMoment::Offer { .. }))).await;
    rig.call("pay.offer_take", json!({ "id": "o1" })).await;
    moment(&rig, Option::is_none).await;
    rig.call("pay.close", json!(null)).await;

    rig.notice.emit(&common::star::FakeNotice::SuperlikeLimit {
        urn: "u".to_string(),
    });
    moment(&rig, |m| matches!(m, Some(PayMoment::Offer { .. }))).await;
}
