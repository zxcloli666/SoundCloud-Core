use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use common::START_SECS;
use common::star::{DAY, DEC_15, StarRig, wait_count};
use common::star_data::{Sub, World, gone, ok};
use sc_api::testing::{Hit, Reply};
use sc_pay::{
    DISCORD_KEY, MOMENT_KEY, OFFER_KEY, PayMoment, PayMomentView, PayWinbackView, SUBSCRIPTION_KEY,
    WINBACK_KEY,
};
use serde_json::json;

fn stats(plays: Arc<AtomicI64>) -> impl Fn(&Hit) -> Reply + Send + Sync + 'static {
    move |hit| {
        if hit
            .path
            .starts_with("/history/stats?period=year&utcOffset=0")
        {
            return ok(&json!({ "totals": { "plays": plays.load(Ordering::SeqCst) } }));
        }
        gone(hit)
    }
}

async fn recap_rig(dir: &std::path::Path, plays: i64) -> StarRig {
    let world = World::new(&Sub::free());
    let rig = StarRig::start(
        dir,
        DEC_15,
        world.handler(),
        stats(Arc::new(AtomicI64::new(plays))),
    )
    .await;
    rig.sign_in().await;
    rig
}

#[tokio::test]
async fn the_recap_nudge_needs_the_window_enough_plays_and_no_dismissal() {
    let dir = tempfile::tempdir().unwrap();
    let rig = recap_rig(dir.path(), 25).await;
    let moment = rig
        .wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await
        .moment;
    assert!(matches!(moment, Some(PayMoment::Recap { year: 2026, .. })));
    wait_count(&rig.catalog_server, "/history/stats", 1).await;
    rig.call("pay.moment_dismiss", json!({ "key": "recap:2026" }))
        .await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
    rig.settle().await;
    assert_eq!(rig.catalog_server.count("/history/stats"), 1);

    let few = tempfile::tempdir().unwrap();
    let rig = recap_rig(few.path(), 5).await;
    wait_count(&rig.catalog_server, "/history/stats", 1).await;
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());

    let late = tempfile::tempdir().unwrap();
    let rig = recap_rig(late.path(), 25).await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    rig.clock.wait_sleeper().await;
    rig.clock.advance(27 * DAY as u64 * 1_000);
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_none())
        .await;
}

#[tokio::test]
async fn server_recap_window_overrides_local_clock_in_both_directions() {
    let dir = tempfile::tempdir().unwrap();
    let rig = recap_rig(dir.path(), 25).await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    rig.pay.set_recap_window(None);
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_none())
        .await;

    let wrong_clock = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::free());
    let rig = StarRig::start(
        wrong_clock.path(),
        START_SECS,
        world.handler(),
        stats(Arc::new(AtomicI64::new(25))),
    )
    .await;
    rig.sign_in().await;
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
    rig.pay.set_recap_window(Some(2026));
    let moment = rig
        .wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await
        .moment;
    assert!(matches!(moment, Some(PayMoment::Recap { year: 2026, .. })));
}

#[tokio::test]
async fn winback_opens_for_a_recent_end_and_stays_closed_after_dismissal_and_restart() {
    let dir = tempfile::tempdir().unwrap();
    let mut sub = Sub::free();
    sub.ended = Some(START_SECS - 5 * DAY);
    let world = World::new(&sub);
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.sign_in().await;
    let view = rig
        .wait_slice::<PayWinbackView>(WINBACK_KEY, |v| v.open && v.year.is_some())
        .await;
    assert_eq!(view.key, format!("winback:{}", START_SECS - 5 * DAY));
    assert_eq!(view.lanes.len(), 3);
    assert_eq!(view.lanes[1].free_share, 0.0);
    assert_eq!(view.cta.unwrap().label.key, "pay.moment_get_star");

    rig.call("pay.moment_dismiss", json!({ "key": view.key }))
        .await;
    assert!(!rig.slice::<PayWinbackView>(WINBACK_KEY).open);
    drop(rig);

    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded)
        .await;
    assert!(!rig.slice::<PayWinbackView>(WINBACK_KEY).open);
}

#[tokio::test]
async fn an_old_end_and_an_active_pass_never_open_winback() {
    let dir = tempfile::tempdir().unwrap();
    let mut sub = Sub::free();
    sub.ended = Some(START_SECS - 31 * DAY);
    let world = World::new(&sub);
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.sign_in().await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded)
        .await;
    assert!(!rig.slice::<PayWinbackView>(WINBACK_KEY).open);

    let mut recent = Sub::free();
    recent.ended = Some(START_SECS - DAY);
    world.set_sub(&recent);
    rig.call("pay.refresh_subscription", json!(null)).await;
    assert!(rig.slice::<PayWinbackView>(WINBACK_KEY).open);

    let mut active = Sub::star(START_SECS + 20 * DAY, None);
    active.ended = Some(START_SECS - DAY);
    world.set_sub(&active);
    rig.call("pay.refresh_subscription", json!(null)).await;
    assert!(!rig.slice::<PayWinbackView>(WINBACK_KEY).open);
}

#[tokio::test]
async fn dismissals_survive_a_restart_and_the_old_store_file_is_read() {
    let until = START_SECS + 2 * DAY - 100;
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    let legacy = json!({ "state": { "seen": [format!("expiry:{until}:3")] }, "version": 0 });
    std::fs::write(
        dir.path().join("data/star-moments.json"),
        legacy.to_string(),
    )
    .unwrap();
    let world = World::new(&Sub::star(until, None));
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded)
        .await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());

    rig.clock.wait_sleeper().await;
    rig.clock.advance(DAY as u64 * 1_000);
    let moment = rig
        .wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await
        .moment;
    let Some(PayMoment::Expiry { key, .. }) = moment else {
        panic!("expected the last day nudge");
    };
    rig.call("pay.moment_dismiss", json!({ "key": key })).await;
    drop(rig);

    let rig = StarRig::start(dir.path(), START_SECS + DAY, world.handler(), gone).await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded)
        .await;
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
}

#[tokio::test]
async fn the_os_reminder_is_sent_once_per_step_and_not_again_after_a_restart() {
    let until = START_SECS + 2 * DAY - 100;
    let dir = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::star(until, None));
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    let sent = rig.alerts.all();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].id, format!("os:ends:{until}:3"));
    assert_eq!(sent[0].title.as_deref(), Some("Star Subscription"));
    assert_eq!(sent[0].body, "Ends in 2 days");

    rig.clock.wait_sleeper().await;
    rig.clock.advance(60_000);
    rig.clock.wait_sleeper().await;
    rig.clock.advance(60_000);
    rig.clock.wait_sleeper().await;
    assert_eq!(rig.alerts.all().len(), 1);

    rig.clock.advance(DAY as u64 * 1_000);
    for _ in 0..200 {
        if rig.alerts.all().len() == 2 {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert_eq!(rig.alerts.all()[1].body, "Ends in 1 day");
    drop(rig);

    let rig = StarRig::start(dir.path(), START_SECS + DAY, world.handler(), gone).await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded)
        .await;
    rig.settle().await;
    assert!(rig.alerts.all().is_empty());
}

#[tokio::test]
async fn heartbeat_ticks_write_no_slice_and_logout_clears_everything() {
    let until = START_SECS + 20 * DAY;
    let dir = tempfile::tempdir().unwrap();
    let world = World::new(&Sub::star(until, Some(START_SECS - 4 * 2_629_800)));
    let rig = StarRig::start(dir.path(), START_SECS, world.handler(), gone).await;
    rig.premium.store(true, Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| {
        v.tenure.is_some() && !v.loading
    })
    .await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    rig.settle().await;
    rig.wait_slice::<sc_pay::PaySubscriptionView>(SUBSCRIPTION_KEY, |v| !v.loading)
        .await;
    rig.clock.wait_sleeper().await;
    let keys = [
        MOMENT_KEY,
        OFFER_KEY,
        WINBACK_KEY,
        DISCORD_KEY,
        SUBSCRIPTION_KEY,
    ];
    let snap0: serde_json::Value = rig.slice(SUBSCRIPTION_KEY);
    let before: Vec<u64> = keys.iter().map(|key| rig.version(key)).collect();
    for _ in 0..3 {
        rig.clock.advance(60_000);
        rig.clock.wait_sleeper().await;
    }
    rig.settle().await;
    let after: Vec<u64> = keys.iter().map(|key| rig.version(key)).collect();
    let snap1: serde_json::Value = rig.slice(SUBSCRIPTION_KEY);
    assert_eq!(snap0, snap1);
    assert_eq!(before, after);

    rig.call("auth.logout", json!(null)).await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_none())
        .await;
    let sub: sc_pay::PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    assert!(!sub.loaded && sub.tenure.is_none() && sub.line.is_none());
}
