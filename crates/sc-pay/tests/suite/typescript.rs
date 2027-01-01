use std::collections::HashSet;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_pay::PayConfig;
use sc_store::Store;

#[tokio::test]
async fn typescript_exports_pay_without_duplicate_type_names() {
    let dir = tempfile::tempdir().unwrap();
    let closed = Server::closed().await;
    let net = net(dir.path());
    let api = Api::new(net.clone(), endpoints(&closed, &closed, &closed));
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(dir.path());
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    sc_pay::register(&mut builder, &net, &auth, &api, PayConfig::default());
    let app = builder.build();

    let ts = app.typescript();

    for marker in [
        "\"pay.plans\"",
        "\"pay.chooser\"",
        "\"pay.order\"",
        "\"pay.subscription\"",
        "\"pay.binds\"",
        "\"pay.card_link\"",
        "\"pay.sbp_link\"",
        "\"pay.shared\"",
        "\"pay.redeem\"",
        "\"pay.growth\"",
        "\"pay.partner\"",
        "\"pay.notice\"",
        "\"pay.open\"",
        "\"pay.close\"",
        "\"pay.back\"",
        "\"pay.checkout\"",
        "\"pay.shop_checkout\"",
        "\"pay.continue_subscription\"",
        "\"pay.trial_checkout\"",
        "\"pay.order_refresh_qr\"",
        "\"pay.card_link_submit\"",
        "\"pay.sbp_link_start\"",
        "\"pay.redeem_submit\"",
        "\"pay.shared_join\"",
        "\"pay.refresh_partner\"",
        "\"pay.attach_partner\"",
        "\"pay.set_partner_choice\"",
        "\"pay.stage_pending_ref\"",
        "PartnerBonusView",
        "PartnerAttributionView",
        "PartnerAttachResult",
        "PayAttachPartnerArgs",
        "PayPartnerChoiceArgs",
        "PayStagePendingRefArgs",
        "PayChooserView",
        "PayContinueMode",
        "PayContinuePlan",
        "PayContinueView",
        "PayPausedRenewal",
        "PayOrderView",
        "PayTrialMode",
        "PayOrderFailure",
        "PayCardFailure",
        "PaySbpFailure",
        "PayTrialRefusal",
        "PayRedeemFailure",
        "PaySharedFailure",
        "PayStarStatus",
        "PayNotice",
        "\"pay.offer\"",
        "\"pay.moment\"",
        "\"pay.winback\"",
        "\"pay.discord\"",
        "\"pay.viewer_aura\"",
        "\"pay.aura_presets\"",
        "\"pay_profile:\"",
        "\"pay_artist:\"",
        "\"pay.offer_dismiss\"",
        "\"pay.offer_take\"",
        "\"pay.refresh_offer\"",
        "\"pay.moment_dismiss\"",
        "\"pay.discord_open\"",
        "\"pay.profile_load\"",
        "\"pay.artist_load\"",
        "\"pay.aura_pick\"",
        "\"pay.aura_pick_custom\"",
        "\"pay.set_viewer_accent\"",
        "\"pay.set_tz_offset\"",
        "PayMoment",
        "PayOfferView",
        "PayAura",
        "PayTenure",
        "PayText",
        "PayProfileView",
        "PayArtistView",
        "PayLocalizedText",
        "PayPromo",
        "PayPlanBonusTag",
        "PayOrderPromoBonus",
    ] {
        assert!(ts.contains(marker), "missing {marker} in generated TS");
    }

    let mut seen = HashSet::new();
    for line in ts.lines() {
        let trimmed = line.trim_start();
        let name = trimmed
            .strip_prefix("export type ")
            .or_else(|| trimmed.strip_prefix("export interface "))
            .and_then(|rest| rest.split([' ', '=', '<', '{']).next());
        if let Some(name) = name {
            assert!(
                seen.insert(name.to_string()),
                "duplicate exported TS type: {name}"
            );
        }
    }
    assert!(seen.len() >= 50);
}
