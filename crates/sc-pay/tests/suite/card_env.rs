use crate::common;

use std::time::Duration;

use common::fixtures::{
    binds_payload, env_card_bundle, plans_payload, shared_none_payload, subscription_payload,
    trial_available,
};
use common::{Rig, START_SECS, ScriptedFetch};
use sc_api::testing::Reply;
use sc_pay_card::Response;
use serde_json::{Value, json};

async fn rig(fetch: std::sync::Arc<ScriptedFetch>) -> Rig {
    let bundle = env_card_bundle();
    let rig = Rig::start(
        move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/api/plans" => Reply::json(200, &plans_payload().to_string()),
                "/api/me/subscription" => Reply::json(
                    200,
                    &subscription_payload(false, Value::Null, trial_available()).to_string(),
                ),
                "/api/binds" => Reply::json(200, &binds_payload("none", "none").to_string()),
                "/api/shared" => Reply::json(200, &shared_none_payload().to_string()),
                "/api/binds/start" => Reply::json(
                    200,
                    &json!({
                        "api": 2,
                        "state": "open",
                        "session_id": 5,
                        "method": "card_intl",
                        "flow": "card_form",
                        "expires_at": START_SECS + 600,
                        "runner": { "bundle": bundle, "params": {} }
                    })
                    .to_string(),
                ),
                _ => Reply::json(200, "{}"),
            }
        },
        vec![],
        Some(fetch),
    )
    .await;
    rig.sign_in().await;
    rig
}

async fn session_env(rig: &Rig, fetch: &ScriptedFetch) -> Value {
    let before = fetch.bodies().len();
    rig.call(
        "pay.card_link_start",
        json!({ "method": "card_intl", "trial": false, "for_checkout": false }),
    )
    .await;
    rig.call(
        "pay.card_link_submit",
        json!({ "number": "4242424242424242", "expiry": "12/30", "cvv": "737" }),
    )
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while fetch.bodies().len() == before {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    rig.call("pay.card_link_cancel", Value::Null).await;
    serde_json::from_str(&fetch.bodies()[before]).unwrap()
}

async fn wait_env(rig: &Rig, language: &str, tz: i32) {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let env = rig.pay.card_env();
            if env.language == language && env.tz_offset == tz {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_new_card_session_reads_the_current_language_and_time_zone() {
    let fetch = ScriptedFetch::new(|_| Response {
        status: 200,
        body: b"{}".to_vec(),
        error: None,
    });
    let rig = rig(fetch.clone()).await;

    assert_eq!(
        session_env(&rig, &fetch).await,
        json!({ "language": "en-US", "tz": 0 })
    );

    rig.settings.update(|s| s.language = "ru".to_string());
    rig.call("pay.set_tz_offset", json!({ "minutes": -180 }))
        .await;
    wait_env(&rig, "ru-RU", -180).await;
    assert_eq!(
        session_env(&rig, &fetch).await,
        json!({ "language": "ru-RU", "tz": -180 })
    );

    rig.settings.update(|s| s.language = "pt".to_string());
    rig.call("pay.set_tz_offset", json!({ "minutes": 240 }))
        .await;
    wait_env(&rig, "pt-BR", 240).await;
    assert_eq!(
        session_env(&rig, &fetch).await,
        json!({ "language": "pt-BR", "tz": 240 })
    );
}
