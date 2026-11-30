mod common;

use std::time::Duration;

use sc_api::testing::{Reply, Server, app_builder};
use sc_api::{HOSTS_KEY, register};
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
    register(&mut builder, &rig.api);
    let app = builder.build();

    let hosts = slice_until(&app, |hosts| hosts["main"] == "up").await;
    assert_eq!(hosts["net"], "online");
    assert_eq!(hosts["failover"], "none");
    assert_eq!(hosts["bannerDismissed"], false);

    app.dispatch("api.dismiss_banner", Value::Null)
        .await
        .unwrap();
    app.dispatch("api.dismiss_modal", Value::Null)
        .await
        .unwrap();
    slice_until(&app, |hosts| {
        hosts["bannerDismissed"] == true && hosts["modalDismissed"] == true
    })
    .await;
    app.dispatch("api.reopen_modal", Value::Null).await.unwrap();
    slice_until(&app, |hosts| hosts["modalDismissed"] == false).await;

    app.dispatch("api.probe", json!({ "force": true }))
        .await
        .unwrap();
    assert!(
        app.dispatch("api.probe", json!({ "force": true, "extra": 1 }))
            .await
            .is_err()
    );
}
