use crate::common;

use common::START_SECS;
use common::star::{DAY, StarRig};
use common::star_data::{Sub, World, gone, renewal};
use sc_pay::{
    DISCORD_KEY, MOMENT_KEY, OFFER_KEY, PayDiscordView, PayMomentView, PayOfferSlice,
    PaySharedView, PaySourceCategory, PayStarStatus, PaySubscriptionView, PayWinbackView,
    SHARED_KEY, SUBSCRIPTION_KEY, WINBACK_KEY, tenure_of,
};
use serde_json::{Value, json};

const MONTH: i64 = 2_629_800;

async fn start(sub: Sub) -> (tempfile::TempDir, StarRig) {
    let dir = tempfile::tempdir().unwrap();
    let rig = StarRig::start(dir.path(), START_SECS, World::new(&sub).handler(), gone).await;
    rig.premium
        .store(sub.premium, std::sync::atomic::Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && !v.loading)
        .await;
    (dir, rig)
}

#[tokio::test]
async fn tenure_tiers_follow_the_month_thresholds() {
    assert!(tenure_of(None, START_SECS).is_none());
    let new = tenure_of(Some(START_SECS - DAY), START_SECS).unwrap();
    assert_eq!((new.tier, new.next_tier, new.months), (0, Some(1), 0));
    assert!(new.ring_permille >= 20);
    assert_eq!(new.months_to_next, 3);
    let three = tenure_of(Some(START_SECS - 3 * MONTH), START_SECS).unwrap();
    assert_eq!((three.tier, three.months_to_next), (1, 3));
    let six = tenure_of(Some(START_SECS - 7 * MONTH), START_SECS).unwrap();
    assert_eq!((six.tier, six.months, six.next_tier), (2, 7, Some(3)));
    let year = tenure_of(Some(START_SECS - 13 * MONTH), START_SECS).unwrap();
    assert_eq!(
        (year.tier, year.next_tier, year.ring_permille),
        (3, None, 1000)
    );
}

#[tokio::test]
async fn the_subscription_carries_tenure_and_a_status_line() {
    let since = START_SECS - 7 * MONTH;
    let (_dir, rig) = start(Sub::star(START_SECS + 20 * DAY, Some(since))).await;
    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    let tenure = sub.tenure.unwrap();
    assert_eq!((tenure.tier, tenure.months), (2, 7));
    assert!(matches!(
        sub.status,
        Some(PayStarStatus::Ends { days: 20, .. })
    ));
    assert_eq!(sub.line.unwrap().key, "pay.star_until");
}

#[tokio::test]
async fn the_line_names_the_charge_the_trial_or_the_end() {
    let mut sub = Sub::star(START_SECS + 5 * DAY, None);
    sub.renews = true;
    sub.renewal = renewal(START_SECS + 5 * DAY, false);
    let (_dir, rig) = start(sub).await;
    let line = rig
        .slice::<PaySubscriptionView>(SUBSCRIPTION_KEY)
        .line
        .unwrap();
    assert_eq!(line.key, "pay.status_renews");
    assert!(line.args.contains_key("charge"));

    let mut trial = Sub::star(START_SECS + 5 * DAY, None);
    trial.renews = true;
    trial.renewal = renewal(START_SECS + 5 * DAY, true);
    let (_dir, rig) = start(trial).await;
    let line = rig
        .slice::<PaySubscriptionView>(SUBSCRIPTION_KEY)
        .line
        .unwrap();
    assert_eq!(line.key, "pay.trial_until");

    let (_dir, rig) = start(Sub::star(START_SECS + 2 * DAY, None)).await;
    let line = rig
        .slice::<PaySubscriptionView>(SUBSCRIPTION_KEY)
        .line
        .unwrap();
    assert_eq!(
        (line.key.as_str(), line.count),
        ("pay.moment_expiry_left", Some(2))
    );

    let (_dir, rig) = start(Sub::star(START_SECS + 25 * DAY, None)).await;
    let line = rig
        .slice::<PaySubscriptionView>(SUBSCRIPTION_KEY)
        .line
        .unwrap();
    assert_eq!(line.key, "pay.star_until");
}

#[tokio::test]
async fn discord_is_unlinked_linked_and_translated() {
    let (_dir, rig) = start(Sub::free()).await;
    let view: PayDiscordView = rig.slice(DISCORD_KEY);
    assert!(!view.linked);
    assert_eq!(view.command, "/sc-link");

    let mut linked = Sub::star(START_SECS + 25 * DAY, None);
    linked.discord = json!({
        "discord_id": "1",
        "username": "luna_x",
        "global_name": null,
        "avatar_url": "https://cdn.example/a.png",
        "is_booster": true,
        "has_star_role": true,
        "linked_at": START_SECS,
        "updated_at": START_SECS,
    });
    let (_dir, rig) = start(linked).await;
    let view: PayDiscordView = rig.slice(DISCORD_KEY);
    assert!(view.linked && view.booster && view.star_role);
    assert_eq!(
        (view.name.as_str(), view.initials.as_str()),
        ("luna_x", "L")
    );

    let mut nameless = Sub::star(START_SECS + 25 * DAY, None);
    nameless.discord = json!({
        "discord_id": "2", "username": "", "global_name": "", "avatar_url": null,
        "is_booster": false, "has_star_role": false,
        "linked_at": START_SECS, "updated_at": START_SECS,
    });
    let (_dir, rig) = start(nameless).await;
    assert_eq!(rig.slice::<PayDiscordView>(DISCORD_KEY).name, "Member");
    rig.settings.update(|s| s.language = "ru".to_string());
    let view = rig
        .wait_slice::<PayDiscordView>(DISCORD_KEY, |v| v.name != "Member")
        .await;
    assert_ne!(view.name, "Member");
}

#[tokio::test]
async fn discord_open_uses_the_opener() {
    let (_dir, rig) = start(Sub::free()).await;
    rig.call("pay.discord_open", Value::Null).await;
    assert_eq!(
        rig.opener.urls(),
        vec!["https://discord.gg/xQcGBP8fGG".to_string()]
    );
}

#[tokio::test]
async fn switching_accounts_clears_the_whole_star_state() {
    let (_dir, rig) = start(Sub::star(
        START_SECS + 2 * DAY,
        Some(START_SECS - 7 * MONTH),
    ))
    .await;
    rig.wait_slice::<PayMomentView>(MOMENT_KEY, |v| v.moment.is_some())
        .await;
    rig.call("pay.profile_load", json!({ "urn": "soundcloud:users:9" }))
        .await;
    rig.call("auth.logout", Value::Null).await;
    rig.settle().await;
    assert!(rig.slice::<PayMomentView>(MOMENT_KEY).moment.is_none());
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
    assert!(!rig.slice::<PaySubscriptionView>(SUBSCRIPTION_KEY).loaded);
    assert!(!rig.slice::<PayDiscordView>(DISCORD_KEY).linked);
    assert!(!rig.slice::<PayWinbackView>(WINBACK_KEY).open);
    assert!(
        rig.app
            .snapshot(&["pay_profile:".to_string()])
            .slices
            .is_empty()
    );
}

#[tokio::test]
async fn primary_source_picks_latest_end_and_days_left_updates_across_midnight() {
    let midnight = 1_800_057_600;
    let before_midnight = midnight - 30;
    let sub_json = json!({
        "api": 2,
        "premium": true,
        "premium_until": midnight,
        "star_since": before_midnight - 10 * DAY,
        "last_ended_at": null,
        "sources": [
            { "category": "trial", "ends_at": midnight - 10, "renews": false },
            { "category": "shared", "ends_at": midnight + DAY, "renews": false },
            { "category": "gift", "ends_at": midnight, "renews": false }
        ],
        "renewal": null,
        "trial": { "available": false, "days": 3, "methods": [], "reason": null, "active": null },
        "discord": null
    });
    let shared_json = json!({
        "api": 2,
        "role": "member",
        "owner": null,
        "member_of": {
            "owner_sc_user_id": "soundcloud:users:1",
            "tier": "family",
            "ends_at": midnight
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let rig = StarRig::start(
        dir.path(),
        before_midnight,
        move |hit| {
            let path = common::route(hit);
            match path {
                "/api/me/subscription" => common::star_data::ok(&sub_json),
                "/api/shared" => common::star_data::ok(&shared_json),
                _ => common::star_data::base(path, &sub_json).unwrap_or_else(|| gone(hit)),
            }
        },
        gone,
    )
    .await;
    rig.premium.store(true, std::sync::atomic::Ordering::SeqCst);
    rig.sign_in().await;
    rig.wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && !v.loading)
        .await;
    rig.call("pay.refresh_shared", Value::Null).await;

    let sub: PaySubscriptionView = rig.slice(SUBSCRIPTION_KEY);
    let primary = sub.primary_source.as_ref().expect("primary source");
    assert_eq!(primary.category, PaySourceCategory::Shared);
    assert_eq!(primary.ends_at, midnight + DAY);
    assert_eq!(sub.days_left, 2);

    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.member_days_left, 1);

    rig.clock.wait_sleep(30_000).await;
    rig.clock.advance(30_000);

    let sub_after = rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.days_left == 1)
        .await;
    assert_eq!(sub_after.days_left, 1);
    let shared_after = rig
        .wait_slice::<PaySharedView>(SHARED_KEY, |v| v.member_days_left == 0)
        .await;
    assert_eq!(shared_after.member_days_left, 0);

    let last_day_dir = tempfile::tempdir().unwrap();
    let sub_last = common::star_data::Sub::star(midnight, None).json();
    let last_rig = StarRig::start(
        last_day_dir.path(),
        before_midnight,
        move |hit| {
            let path = common::route(hit);
            common::star_data::base(path, &sub_last).unwrap_or_else(|| gone(hit))
        },
        gone,
    )
    .await;
    last_rig
        .premium
        .store(true, std::sync::atomic::Ordering::SeqCst);
    last_rig.sign_in().await;
    let before = last_rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && !v.loading)
        .await;
    assert_eq!(before.days_left, 1);
    last_rig.clock.wait_sleep(30_000).await;
    last_rig.clock.advance(30_000);
    let after = last_rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.days_left == 0)
        .await;
    assert_eq!(after.days_left, 0);
    assert!(after.primary_source.is_none());
}

#[tokio::test]
async fn expired_trial_source_is_not_picked_as_primary_source() {
    let sub_json = json!({
        "api": 2,
        "premium": false,
        "premium_until": 0,
        "star_since": null,
        "last_ended_at": START_SECS - 30 * DAY,
        "sources": [
            { "category": "trial", "ends_at": START_SECS - 30 * DAY, "renews": false }
        ],
        "renewal": null,
        "trial": { "available": false, "days": 3, "methods": [], "reason": null, "active": null },
        "discord": null
    });
    let dir = tempfile::tempdir().unwrap();
    let rig = StarRig::start(
        dir.path(),
        START_SECS,
        move |hit| {
            let path = common::route(hit);
            common::star_data::base(path, &sub_json).unwrap_or_else(|| gone(hit))
        },
        gone,
    )
    .await;
    rig.sign_in().await;
    let sub = rig
        .wait_slice::<PaySubscriptionView>(SUBSCRIPTION_KEY, |v| v.loaded && !v.loading)
        .await;
    assert!(!sub.premium);
    assert!(sub.primary_source.is_none());
    assert_eq!(sub.days_left, 0);
    assert!(sub.status.is_none());
}
