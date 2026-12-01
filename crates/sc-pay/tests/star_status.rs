mod common;

use common::START_SECS;
use common::star::{DAY, StarRig};
use common::star_data::{Sub, World, gone, renewal};
use sc_pay::{
    DISCORD_KEY, MOMENT_KEY, OFFER_KEY, PayDiscordView, PayMomentView, PayOfferSlice,
    PayStarStatus, PaySubscriptionView, PayWinbackView, SUBSCRIPTION_KEY, WINBACK_KEY, tenure_of,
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
