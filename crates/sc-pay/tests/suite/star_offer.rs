use crate::common;

use std::sync::{Arc, Mutex};

use common::star::{StarRig, wait_count};
use common::star_data::{Sub, base, gone, no_offer, offer_json, ok};
use common::{START_SECS, route};
use sc_api::testing::Reply;
use sc_pay::{CHOOSER_KEY, OFFER_KEY, PayChooserView, PayOfferSlice};
use serde_json::{Value, json};

const OFFER: &str = "/api/me/offer";

fn world(
    offer: &Arc<Mutex<Value>>,
    status: &Arc<Mutex<u16>>,
) -> impl Fn(&sc_api::testing::Hit) -> Reply + use<> {
    let (offer, status) = (offer.clone(), status.clone());
    move |hit| {
        let path = route(hit);
        let code = *status.lock().unwrap();
        if path == OFFER {
            return Reply::json(code, &offer.lock().unwrap().to_string());
        }
        if path.starts_with("/api/me/offer/") {
            return ok(&no_offer());
        }
        base(path, &Sub::free().json()).unwrap_or_else(|| gone(hit))
    }
}

#[tokio::test]
async fn the_offer_is_fetched_formatted_and_refetched_on_focus_and_the_timer() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(Mutex::new(offer_json("o1", Some(START_SECS + 7_200))));
    let status = Arc::new(Mutex::new(200u16));
    let rig = StarRig::start(dir.path(), START_SECS, world(&offer, &status), gone).await;
    rig.sign_in().await;

    let view = rig
        .wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await
        .offer
        .unwrap();
    assert_eq!(view.price, "99\u{a0}₽");
    assert_eq!(view.second_price, None);
    assert_eq!(view.list_price.as_deref(), Some("199\u{a0}₽"));
    assert_eq!(view.headline.key, "pay.offer_first_m1");
    assert_eq!(view.renews.as_ref().unwrap().key, "pay.offer_renews");
    assert_eq!(view.readout.key, "pay.offer_readout_m1");
    assert_eq!(view.proof.unwrap().count, Some(12));
    assert_eq!(view.window_secs, 48 * 3_600);
    assert_eq!(view.last_day_at, Some(START_SECS + 7_200 - 86_400));
    let hit = &rig.pay_server.hits();
    assert!(
        hit.iter()
            .any(|h| h.path == "/api/me/offer?device_id=dev-test-1")
    );
    assert_eq!(rig.pay_server.count(OFFER), 1);

    rig.call("pay.open", json!({ "offer_id": "o1" })).await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.offer_id.as_deref(), Some("o1"));
    assert_eq!(chooser.offer_second_text, None);
    assert_eq!(chooser.offer_renews_text.as_deref(), Some("199 ₽"));
    rig.call("pay.close", json!(null)).await;

    rig.clock.wait_sleeper().await;
    rig.clock.advance(60_000);
    rig.focus(true);
    rig.focus(false);
    rig.clock.wait_sleeper().await;
    rig.clock.advance(5 * 60_000);
    rig.focus(true);
    wait_count(&rig.pay_server, OFFER, 2).await;
    rig.settle().await;
    assert_eq!(rig.pay_server.count(OFFER), 2);

    rig.clock.wait_sleeper().await;
    rig.clock.advance(30 * 60_000);
    wait_count(&rig.pay_server, OFFER, 3).await;
    rig.settle().await;
    assert_eq!(rig.pay_server.count(OFFER), 3);
}

#[tokio::test]
async fn an_ended_offer_clears_the_slice_and_the_chooser_and_is_asked_once() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(Mutex::new(offer_json("o1", Some(START_SECS + 600))));
    let status = Arc::new(Mutex::new(200u16));
    let rig = StarRig::start(dir.path(), START_SECS, world(&offer, &status), gone).await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.call("pay.open", json!({ "offer_id": "o1" })).await;
    assert!(rig.slice::<PayChooserView>(CHOOSER_KEY).offer_id.is_some());

    rig.clock.wait_sleeper().await;
    rig.clock.advance(601_000);
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_none())
        .await;
    rig.wait_slice::<PayChooserView>(CHOOSER_KEY, |v| v.offer_id.is_none())
        .await;
    wait_count(&rig.pay_server, OFFER, 2).await;

    rig.clock.wait_sleeper().await;
    rig.clock.advance(60_000);
    rig.clock.wait_sleeper().await;
    rig.clock.advance(60_000);
    rig.clock.wait_sleeper().await;
    rig.settle().await;
    assert_eq!(rig.pay_server.count(OFFER), 2);
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
}

#[tokio::test]
async fn missing_offers_clear_and_failures_keep_the_last_offer() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(Mutex::new(offer_json("o1", Some(START_SECS + 86_400))));
    let status = Arc::new(Mutex::new(200u16));
    let rig = StarRig::start(dir.path(), START_SECS, world(&offer, &status), gone).await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;

    *status.lock().unwrap() = 500;
    rig.call("pay.refresh_offer", json!(null)).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_some());

    *offer.lock().unwrap() = json!({ "offer": null });
    *status.lock().unwrap() = 200;
    rig.call("pay.refresh_offer", json!(null)).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());

    *offer.lock().unwrap() = offer_json("o2", None);
    rig.call("pay.refresh_offer", json!(null)).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_some());
    *status.lock().unwrap() = 404;
    rig.call("pay.refresh_offer", json!(null)).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
}

#[tokio::test]
async fn dismissing_clears_the_offer_and_tells_the_server_and_logout_clears_state() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(Mutex::new(offer_json("o1", Some(START_SECS + 86_400))));
    let status = Arc::new(Mutex::new(200u16));
    let rig = StarRig::start(dir.path(), START_SECS, world(&offer, &status), gone).await;
    rig.sign_in().await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.call("pay.offer_dismiss", json!({ "id": "o1" })).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
    assert_eq!(rig.pay_server.count("/api/me/offer/o1/dismiss"), 1);

    rig.call("pay.refresh_offer", json!(null)).await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await;
    rig.call("auth.logout", json!(null)).await;
    rig.wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_none())
        .await;
    rig.call("pay.refresh_offer", json!(null)).await;
    assert!(rig.slice::<PayOfferSlice>(OFFER_KEY).offer.is_none());
}

#[tokio::test]
async fn offer_with_second_price_populates_ladder_views_in_rub_and_usd() {
    let dir = tempfile::tempdir().unwrap();
    let offer = Arc::new(Mutex::new(json!({
        "api": 2,
        "offer": {
            "id": "o-ladder",
            "plan_id": "m1",
            "price": { "RUB": 99, "USD": 149 },
            "second_price": { "RUB": 199, "USD": 299 },
            "list_price": { "RUB": 299, "USD": 499 },
            "currency": "RUB",
            "requires_bind": false,
            "grant_days": 30,
            "renews_at_price": { "RUB": 299, "USD": 499 },
            "ends_at": Some(START_SECS + 7_200),
            "proof": { "plays": 12, "days": 3 },
        }
    })));
    let status = Arc::new(Mutex::new(200u16));
    let rig = StarRig::start(dir.path(), START_SECS, world(&offer, &status), gone).await;
    rig.sign_in().await;

    let view = rig
        .wait_slice::<PayOfferSlice>(OFFER_KEY, |v| v.offer.is_some())
        .await
        .offer
        .unwrap();
    assert_eq!(view.second_price.as_deref(), Some("199\u{a0}₽"));
    let renews = view.renews.as_ref().unwrap();
    assert_eq!(renews.key, "pay.offer_renews_ladder");
    assert_eq!(
        renews.args.get("second").map(String::as_str),
        Some("199\u{a0}₽")
    );
    assert_eq!(
        renews.args.get("price").map(String::as_str),
        Some("299\u{a0}₽")
    );
    assert!(renews.args.contains_key("date"));
    assert_eq!(view.readout.key, "pay.offer_readout_ladder");
    assert_eq!(
        view.readout.args.get("second").map(String::as_str),
        Some("199\u{a0}₽")
    );
    assert_eq!(
        view.readout.args.get("price").map(String::as_str),
        Some("299\u{a0}₽")
    );

    rig.call("pay.open", json!({ "offer_id": "o-ladder" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.offer_second_text.as_deref(), Some("199 ₽"));
    assert_eq!(chooser.offer_renews_text.as_deref(), Some("299 ₽"));

    rig.call("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await;
    let chooser: PayChooserView = rig.slice(CHOOSER_KEY);
    assert_eq!(chooser.offer_second_text.as_deref(), Some("$2.99"));
    assert_eq!(chooser.offer_renews_text.as_deref(), Some("$4.99"));
}
