use crate::common;
use crate::partner_bonus::{attached_view, sign_in_app, start_catalog, start_with_dir, wait_hits};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use common::fixtures::{not_found, standard};
use common::{Rig, route};
use sc_api::testing::{Reply, Server};
use sc_pay::{PARTNER_KEY, PartnerAttachResult, PartnerBonusView, PendingPartnerRef};
use serde_json::{Value, json};

#[tokio::test]
async fn pending_ref_persists_across_restart_and_attaches_on_sign_in() {
    let dir = tempfile::tempdir().unwrap();
    let catalog = start_catalog().await;
    let pay_server = Server::start(|hit| {
        let path = route(hit);
        standard(path).unwrap_or_else(|| match (hit.method.as_str(), path) {
            ("POST", "/api/partners/attach") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let slug = body["slug"].as_str().unwrap();
                let choice = body["choice"].as_str().unwrap_or("days");
                Reply::json(200, &attached_view(slug, choice).to_string())
            }
            ("GET", "/api/me/partner-bonus") => Reply::json(
                200,
                r#"{"status":"eligible","ineligible_reason":null,"attribution":null}"#,
            ),
            _ => not_found(),
        })
    })
    .await;

    {
        let (app, pay) = start_with_dir(dir.path(), &pay_server, &catalog, None).await;
        pay.handle_ref_link("VANYA".into(), Some("discount".into()));
        assert_eq!(
            pay.pending_ref(),
            Some(PendingPartnerRef {
                slug: "vanya".into(),
                choice: Some("discount".into()),
                via: "deeplink".into(),
            })
        );
        drop(pay);
        drop(app);
    }

    let (app, pay) = start_with_dir(dir.path(), &pay_server, &catalog, None).await;
    assert_eq!(
        pay.pending_ref(),
        Some(PendingPartnerRef {
            slug: "vanya".into(),
            choice: Some("discount".into()),
            via: "deeplink".into(),
        })
    );

    sign_in_app(&app, &pay).await;
    wait_hits(&pay_server, "/api/partners/attach", 1).await;

    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let view = pay.partner_view();
            if view.status == "attached" && pay.pending_ref().is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    let hits = pay_server.hits();
    let attach = hits
        .iter()
        .find(|h| route(h) == "/api/partners/attach")
        .unwrap();
    let body: Value = serde_json::from_str(&attach.body).unwrap();
    assert_eq!(body["slug"], "vanya");
    assert_eq!(body["choice"], "discount");
    assert_eq!(body["via"], "deeplink");
    assert_eq!(pay.partner_view().attribution.unwrap().choice, "discount");
}

#[tokio::test]
async fn pending_ref_clears_on_terminal_4xx_and_keeps_on_5xx_until_retry() {
    let fail_server = Arc::new(AtomicBool::new(true));
    let fail_h = fail_server.clone();
    let terminal_mode = Arc::new(AtomicUsize::new(0));
    let terminal_h = terminal_mode.clone();

    let rig = Rig::start(
        move |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match (hit.method.as_str(), path) {
                ("POST", "/api/partners/attach") => {
                    if fail_h.load(Ordering::SeqCst) {
                        return Reply::json(503, r#"{"message":"temporarily_unavailable"}"#);
                    }
                    match terminal_h.load(Ordering::SeqCst) {
                        1 => Reply::json(404, r#"{"message":"partner_link_not_found"}"#),
                        2 => Reply::json(403, r#"{"message":"partner_ineligible_recent"}"#),
                        _ => {
                            let body: Value = serde_json::from_str(&hit.body).unwrap();
                            Reply::json(
                                200,
                                &attached_view(body["slug"].as_str().unwrap(), "days").to_string(),
                            )
                        }
                    }
                }
                ("GET", "/api/me/partner-bonus") => Reply::json(
                    200,
                    r#"{"status":"ineligible","ineligible_reason":"recent_star","attribution":null}"#,
                ),
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;

    rig.sign_in().await;
    rig.pay.handle_ref_link("retryme".into(), None);
    wait_hits(&rig.pay_server, "/api/partners/attach", 1).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(
        rig.pay.pending_ref().map(|p| p.slug),
        Some("retryme".to_string())
    );

    fail_server.store(false, Ordering::SeqCst);
    terminal_mode.store(1, Ordering::SeqCst);
    rig.pay.handle_ref_link("missing".into(), None);
    wait_hits(&rig.pay_server, "/api/partners/attach", 2).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if rig.pay.pending_ref().is_none() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();

    terminal_mode.store(2, Ordering::SeqCst);
    rig.pay.handle_ref_link("inelig".into(), None);
    wait_hits(&rig.pay_server, "/api/partners/attach", 3).await;
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if rig.pay.pending_ref().is_none() && rig.pay.partner_view().status == "ineligible" {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn logged_out_attach_partner_and_stage_pending_ref_stage_until_sign_in() {
    let rig = Rig::start(
        |hit| {
            let path = route(hit);
            standard(path).unwrap_or_else(|| match (hit.method.as_str(), path) {
                ("POST", "/api/partners/attach") => {
                    let body: Value = serde_json::from_str(&hit.body).unwrap();
                    let slug = body["slug"].as_str().unwrap();
                    let choice = body["choice"].as_str().unwrap_or("days");
                    Reply::json(200, &attached_view(slug, choice).to_string())
                }
                _ => not_found(),
            })
        },
        vec![],
        None,
    )
    .await;

    let staged: PartnerAttachResult = serde_json::from_value(
        rig.app
            .dispatch(
                "pay.attach_partner",
                json!({ "slug": "creator_1", "choice": "days" }),
            )
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(staged.ok);
    assert!(staged.staged);
    assert_eq!(
        rig.pay.pending_ref(),
        Some(PendingPartnerRef {
            slug: "creator_1".into(),
            choice: Some("days".into()),
            via: "manual_code".into(),
        })
    );

    rig.app
        .dispatch(
            "pay.stage_pending_ref",
            json!({ "slug": "creator_2", "choice": "discount" }),
        )
        .await
        .unwrap();
    assert_eq!(
        rig.pay.pending_ref(),
        Some(PendingPartnerRef {
            slug: "creator_2".into(),
            choice: Some("discount".into()),
            via: "deeplink".into(),
        })
    );

    let err = rig
        .app
        .dispatch("pay.stage_pending_ref", json!({ "slug": "no" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, "invalid_slug");

    rig.sign_in().await;
    rig.wait_slice(PARTNER_KEY, |v: &PartnerBonusView| v.status == "attached")
        .await;
    let slice: PartnerBonusView = rig.slice(PARTNER_KEY);
    assert_eq!(slice.attribution.as_ref().unwrap().slug, "creator_2");
    assert_eq!(slice.attribution.as_ref().unwrap().choice, "discount");
    assert!(rig.pay.pending_ref().is_none());
}
