use crate::common;

use std::time::Duration;

use sc_api::testing::{Reply, Server, app_builder};
use sc_api::{HOSTS_KEY, register};
use sc_store::Store;
use serde_json::{Value, json};

use common::rig;

async fn slice_until(app: &sc_app::App, check: impl Fn(&Value) -> bool) -> Value {
    for _ in 0..500 {
        if let Some(slice) = app.store().get(HOSTS_KEY)
            && check(&slice.value)
        {
            return (*slice.value).clone();
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the hosts slice never reached the expected state");
}

#[tokio::test]
async fn register_boots_a_probe_mirrors_hosts_and_takes_dismissals() {
    let main = Server::start(|_| Reply::json(200, "{}")).await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    let mut builder = app_builder(rig.dir.path());
    let store = Store::new(
        rig.dir.path().join("state"),
        tokio::runtime::Handle::current(),
    )
    .with_throttle(Duration::from_millis(20));
    register(&mut builder, &store, &rig.api).unwrap();
    let app = builder.build();

    let hosts = slice_until(&app, |hosts| hosts["main"] == "up").await;
    assert_eq!(hosts["net"], "online");
    assert_eq!(hosts["failover"], "none");
    assert_eq!(hosts["banner_dismissed"], false);

    app.dispatch("api.dismiss_banner", Value::Null)
        .await
        .unwrap();
    app.dispatch("api.dismiss_modal", Value::Null)
        .await
        .unwrap();
    slice_until(&app, |hosts| {
        hosts["banner_dismissed"] == true && hosts["modal_dismissed"] == true
    })
    .await;
    app.dispatch("api.reopen_modal", Value::Null).await.unwrap();
    slice_until(&app, |hosts| hosts["modal_dismissed"] == false).await;

    app.dispatch("api.probe", json!({ "force": true }))
        .await
        .unwrap();
    assert!(
        app.dispatch("api.probe", json!({ "force": true, "extra": 1 }))
            .await
            .is_err()
    );
}

#[tokio::test]
async fn offline_bypass_imports_once_suppresses_failover_and_clears_on_sign_in() {
    let main = Server::start(|_| Reply::json(503, "{}")).await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    let data = rig.dir.path().join("data");
    std::fs::create_dir_all(&data).unwrap();
    let legacy = data.join("sc-app-status.json");
    std::fs::write(&legacy, r#"{"state":{"offlineBypass":true},"version":0}"#).unwrap();

    let mut builder = app_builder(rig.dir.path());
    let store = Store::new(
        rig.dir.path().join("state"),
        tokio::runtime::Handle::current(),
    )
    .with_throttle(Duration::from_millis(20));
    register(&mut builder, &store, &rig.api).unwrap();
    let app = builder.build();

    let hosts = slice_until(&app, |hosts| hosts["offline_bypass"] == true).await;
    assert_eq!(hosts["offline"], true);
    assert_eq!(hosts["failover"], "none");

    let status_file = rig.dir.path().join("state").join("app_status.json");
    for _ in 0..200 {
        if std::fs::read_to_string(&status_file).is_ok_and(|text| {
            text.contains("\"offline_bypass\": true") || text.contains("\"offline_bypass\":true")
        }) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(status_file.exists());

    app.dispatch("api.set_offline_bypass", json!({ "enabled": false }))
        .await
        .unwrap();
    let hosts = slice_until(&app, |hosts| hosts["offline_bypass"] == false).await;
    assert_eq!(hosts["offline"], false);

    app.dispatch("api.set_offline_bypass", json!({ "enabled": true }))
        .await
        .unwrap();
    slice_until(&app, |hosts| hosts["offline_bypass"] == true).await;

    rig.api.set_session(Some(sc_api::Session {
        token: "tok".into(),
        premium: false,
    }));
    let hosts = slice_until(&app, |hosts| hosts["offline_bypass"] == false).await;
    assert_eq!(hosts["offline"], false);

    for _ in 0..200 {
        if std::fs::read_to_string(&status_file).is_ok_and(|text| text.contains("false")) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }

    std::fs::write(&legacy, r#"{"state":{"offlineBypass":true},"version":0}"#).unwrap();
    let api_again = sc_api::Api::new(
        sc_api::testing::net(rig.dir.path()),
        sc_api::testing::endpoints(&main.base, &star.base, &Server::closed().await),
    );
    let mut builder_again = app_builder(rig.dir.path());
    let store_again = Store::new(
        rig.dir.path().join("state"),
        tokio::runtime::Handle::current(),
    )
    .with_throttle(Duration::from_millis(20));
    register(&mut builder_again, &store_again, &api_again).unwrap();
    let app_again = builder_again.build();
    let reopened = app_again.store().get(HOSTS_KEY).unwrap();
    assert_eq!(reopened.value["offline_bypass"], false);
}
