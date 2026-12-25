use crate::common;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use common::fixtures::{not_found, order_payload, standard};
use common::{NoWindow, RecordingOpener, Rig, START_MS, START_SECS, bundle_keys_csv, route};
use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, endpoints, net};
use sc_app::{App, Config, NoPicker, Ports};
use sc_pay::testing::{FakePayWindow, HeldClock};
use sc_pay::{
    PARTNER_KEY, PartnerAttachResult, PartnerBonusView, Pay, PayConfig, register_with_clock,
};
use sc_store::Store;
use serde_json::{Value, json};

pub(crate) fn attached_view(slug: &str, choice: &str) -> Value {
    json!({
        "status": "attached",
        "ineligible_reason": null,
        "attribution": {
            "id": "attr-1",
            "partner_id": "part-1",
            "partner_name": "Vanya",
            "slug": slug,
            "choice": choice,
            "allowed_choices": ["days", "discount"],
            "bonus_days": 14,
            "discount_pct": 30,
            "expires_at": START_SECS + 30 * 86_400,
            "attached_at": START_SECS,
            "is_returning": false
        }
    })
}

pub(crate) async fn start_with_dir(
    root: &Path,
    pay_server: &Server,
    catalog_server: &Server,
    source_pay: Option<&str>,
) -> (App, Pay) {
    let closed = Server::closed().await;
    let net = net(root);
    let api = Api::new(
        net.clone(),
        endpoints(&catalog_server.base, &catalog_server.base, &closed),
    );
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(5));
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: RecordingOpener::new(),
        picker: Arc::new(NoPicker),
    };
    let config = Config {
        version: "9.1.0".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let clock = HeldClock::at(START_MS);
    let mut pay_config = PayConfig {
        base: pay_server.base.clone(),
        device_id: Some("dev-test-1".to_string()),
        bundle_keys: bundle_keys_csv(),
        pay_window: Some(FakePayWindow::new(vec![])),
        ..PayConfig::default()
    };
    if let Some(source) = source_pay {
        pay_config = pay_config.with_source_pay(source);
    }
    let pay = register_with_clock(&mut builder, &net, &auth, &api, pay_config, clock);
    let app = builder.build();
    (app, pay)
}

pub(crate) async fn start_catalog() -> Server {
    Server::start(|hit| match route(hit) {
        "/me" => Reply::json(
            200,
            r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#,
        ),
        "/me/subscription" => Reply::json(200, r#"{"premium":false}"#),
        _ => Reply::json(200, "{}"),
    })
    .await
}

pub(crate) async fn sign_in_app(app: &App, pay: &Pay) {
    let mut resets = pay.subscribe_account_resets();
    let before = *resets.borrow_and_update();
    app.dispatch("auth.set_session", json!({ "token": "sess-1" }))
        .await
        .unwrap();
    tokio::time::timeout(
        Duration::from_secs(5),
        resets.wait_for(|&count| count > before),
    )
    .await
    .unwrap()
    .unwrap();
}

pub(crate) async fn wait_hits(server: &Server, path: &str, want: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if server.count(path) >= want {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {want} hits on {path}"));
}

#[tokio::test]
async fn source_pay_sends_header_and_checkout_body_field() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = start_catalog().await;
    let pay_server = Server::start(|hit: &Hit| {
        let path = route(hit);
        standard(path).unwrap_or_else(|| match path {
            "/api/me/partner-bonus" => Reply::json(
                200,
                r#"{"status":"eligible","ineligible_reason":null,"attribution":null}"#,
            ),
            "/api/checkout" => Reply::json(
                200,
                &order_payload("ord-src-1", "granted", "crypto_tg", Value::Null, None).to_string(),
            ),
            _ => not_found(),
        })
    })
    .await;

    let (app, pay) = start_with_dir(dir.path(), &pay_server, &catalog, Some("desktop")).await;
    sign_in_app(&app, &pay).await;
    app.dispatch("pay.open", json!({})).await.unwrap();
    app.dispatch("pay.pick_plan", json!({ "plan_id": "m1" }))
        .await
        .unwrap();
    app.dispatch("pay.pick_method", json!({ "method_id": "crypto_tg" }))
        .await
        .unwrap();
    app.dispatch("pay.checkout", json!(null)).await.unwrap();
    wait_hits(&pay_server, "/api/checkout", 1).await;

    let hits = pay_server.hits();
    let checkout_hit = hits.iter().find(|h| route(h) == "/api/checkout").unwrap();
    assert_eq!(checkout_hit.header("x-pay-source"), Some("desktop"));
    let body: Value = serde_json::from_str(&checkout_hit.body).unwrap();
    assert_eq!(body["source_pay"], "desktop");
    let bonus_hit = hits
        .iter()
        .find(|h| route(h) == "/api/me/partner-bonus")
        .unwrap();
    assert_eq!(bonus_hit.header("x-pay-source"), Some("desktop"));
}

#[tokio::test]
async fn partner_attach_and_choice_update_slice_and_handle_errors() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match (hit.method.as_str(), path) {
                ("GET", "/api/me/partner-bonus") => Reply::json(
                    200,
                    r#"{"status":"eligible","ineligible_reason":null,"attribution":null}"#,
                ),
                ("POST", "/api/partners/attach") => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    if body["slug"] == "myself" {
                        Reply::json(403, r#"{"message":"partner_self_ref"}"#)
                    } else {
                        let choice = body["choice"].as_str().unwrap_or("days");
                        Reply::json(
                            200,
                            &attached_view(body["slug"].as_str().unwrap(), choice).to_string(),
                        )
                    }
                }
                ("PATCH", "/api/me/partner-bonus") => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    let choice = body["choice"].as_str().unwrap();
                    Reply::json(200, &attached_view("vanya", choice).to_string())
                }
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.wait_slice(PARTNER_KEY, |v: &PartnerBonusView| v.status == "eligible")
        .await;

    let bad: PartnerAttachResult = serde_json::from_value(
        rig.app
            .dispatch("pay.attach_partner", json!({ "slug": "x" }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(!bad.ok);
    assert_eq!(bad.error.as_deref(), Some("invalid_slug"));

    let refused: PartnerAttachResult = serde_json::from_value(
        rig.app
            .dispatch("pay.attach_partner", json!({ "slug": "myself" }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(!refused.ok);
    assert_eq!(refused.error.as_deref(), Some("partner_self_ref"));

    let attached: PartnerAttachResult = serde_json::from_value(
        rig.app
            .dispatch(
                "pay.attach_partner",
                json!({ "slug": "VANYA", "choice": "days" }),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(attached.ok);
    assert!(!attached.staged);
    assert_eq!(attached.partner.status, "attached");
    assert_eq!(attached.partner.attribution.as_ref().unwrap().slug, "vanya");

    let switched: PartnerBonusView = serde_json::from_value(
        rig.app
            .dispatch("pay.set_partner_choice", json!({ "choice": "discount" }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(switched.attribution.as_ref().unwrap().choice, "discount");
    assert_eq!(
        rig.slice::<PartnerBonusView>(PARTNER_KEY)
            .attribution
            .unwrap()
            .choice,
        "discount"
    );

    let err = rig
        .app
        .dispatch("pay.set_partner_choice", json!({ "choice": "free" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid_choice");
}

#[tokio::test]
async fn old_pay_server_404_keeps_empty_partner_view_without_error() {
    let rig = Rig::start(
        |hit| standard(route(hit)).unwrap_or_else(not_found),
        vec![],
        None,
    )
    .await;
    rig.sign_in().await;
    wait_hits(&rig.pay_server, "/api/me/partner-bonus", 1).await;
    let view: PartnerBonusView = serde_json::from_value(
        rig.app
            .dispatch("pay.refresh_partner", json!(null))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(view, PartnerBonusView::default());
    assert_eq!(
        rig.slice::<PartnerBonusView>(PARTNER_KEY),
        PartnerBonusView::default()
    );
}
