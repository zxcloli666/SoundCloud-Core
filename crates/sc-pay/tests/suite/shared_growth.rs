use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::fixtures::{
    binds_payload, plans_payload, shared_none_payload, subscription_payload, trial_available,
};
use common::{Rig, START_SECS};
use sc_api::testing::Reply;
use sc_pay::{
    CHOOSER_KEY, GROWTH_KEY, PayChooserView, PayGrowthView, PaySharedFailure, PaySharedRole,
    PaySharedView, SHARED_KEY,
};
use serde_json::{Value, json};

#[tokio::test]
async fn shared_seats_owner_member_and_referral_flows() {
    let role_mode = Arc::new(AtomicUsize::new(0));
    let role_h = role_mode.clone();
    let remove_count = Arc::new(AtomicUsize::new(0));
    let remove_h = remove_count.clone();

    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(true, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => match role_h.load(Ordering::SeqCst) {
                    0 => Reply::json(
                        200,
                        &json!({
                            "role": "owner",
                            "owner": {
                                "tier": "duo",
                                "seats": 1,
                                "ends_at": START_SECS + 30 * 86_400,
                                "invite_code": "JOIN-AAAA-BBBB",
                                "members": [{ "sc_user_id": "soundcloud:users:9", "seat": 1, "joined_at": START_SECS, "removable_at": START_SECS }]
                            },
                            "member_of": null
                        })
                        .to_string(),
                    ),
                    1 => Reply::json(
                        200,
                        &json!({
                            "role": "member",
                            "owner": null,
                            "member_of": {
                                "tier": "duo",
                                "owner_sc_user_id": "soundcloud:users:1",
                                "ends_at": START_SECS + 30 * 86_400
                            }
                        })
                        .to_string(),
                    ),
                    _ => Reply::json(200, &shared_none_payload().to_string()),
                },
                "/api/shared/invite" => Reply::json(200, r#"{"invite_code":"JOIN-CCCC-DDDD"}"#),
                "/api/shared/remove" => {
                    let n = remove_h.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        Reply::json(200, r#"{"ok":true}"#)
                    } else {
                        Reply::json(429, r#"{"message":"removal_limit"}"#)
                    }
                }
                "/api/shared/join" => {
                    role_h.store(1, Ordering::SeqCst);
                    Reply::json(
                        200,
                        &json!({
                            "tier": "duo",
                            "owner_sc_user_id": "soundcloud:users:1",
                            "ends_at": START_SECS + 30 * 86_400
                        })
                        .to_string(),
                    )
                }
                "/api/shared/leave" => {
                    role_h.store(2, Ordering::SeqCst);
                    Reply::json(200, r#"{"ok":true}"#)
                }
                "/api/shared/preview" => Reply::json(
                    200,
                    &json!({
                        "tier": "duo",
                        "from_personal_days": 10,
                        "from_plan_days": 30,
                        "carry_days": 0,
                        "ends_at": START_SECS + 40 * 86_400
                    })
                    .to_string(),
                ),
                "/api/referral/check" => Reply::json(200, r#"{"bonus_days":7}"#),
                "/api/me/gifts" => Reply::json(
                    200,
                    &json!({
                        "gifts": [{ "order_id": "ord-g1", "code": "STAR-GIFT-2345", "plan_id": "m1", "period_days": 30, "created_at": START_SECS, "redeemed": false, "redeemed_at": null }]
                    })
                    .to_string(),
                ),
                "/api/me/referral" => Reply::json(
                    200,
                    &json!({ "code": "REF777", "invited": 2, "days_earned": 14, "bonus_days": 7, "cap": 30 }).to_string(),
                ),
                _ => Reply::json(404, r#"{"message":"not_found"}"#),
            }
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.call("pay.open", json!({})).await;

    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.role, PaySharedRole::Owner);
    assert_eq!(shared.members.len(), 1);

    rig.call("pay.shared_regenerate_invite", json!(null)).await;
    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.owner.as_ref().unwrap().invite_code, "JOIN-CCCC-DDDD");

    rig.call(
        "pay.shared_remove",
        json!({ "member": "soundcloud:users:9" }),
    )
    .await;
    rig.call(
        "pay.shared_remove",
        json!({ "member": "soundcloud:users:9" }),
    )
    .await;
    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.error, Some(PaySharedFailure::RemovalLimit));

    rig.call("pay.set_tier", json!({ "tier": "duo" })).await;
    rig.call("pay.pick_plan", json!({ "plan_id": "m1" })).await;
    rig.call(
        "pay.shared_preview",
        json!({ "tier": "duo", "plan_id": "m1" }),
    )
    .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    let preview = chooser.shared_preview.as_ref().unwrap();
    assert_eq!(preview.from_personal_days, 10);
    assert_eq!(preview.from_plan_days, 30);

    rig.catalog_premium.store(true, Ordering::SeqCst);
    rig.call(
        "pay.redeem_submit",
        json!({ "code": "JOIN-AAAA-BBBB-CCCC" }),
    )
    .await;
    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.role, PaySharedRole::Member);

    rig.catalog_premium.store(false, Ordering::SeqCst);
    rig.call("pay.shared_leave", json!(null)).await;
    let shared: PaySharedView = rig.slice(SHARED_KEY);
    assert_eq!(shared.role, PaySharedRole::None);
    rig.wait_auth_premium(false).await;

    rig.call("pay.check_ref", json!({ "code": "ref777" })).await;
    rig.call("pay.refresh_gifts", json!(null)).await;
    rig.call("pay.refresh_referral", json!(null)).await;
    let growth: PayGrowthView = rig.slice(GROWTH_KEY);
    assert_eq!(growth.gifts.len(), 1);
    assert_eq!(growth.referral.as_ref().unwrap().code, "REF777");
}
