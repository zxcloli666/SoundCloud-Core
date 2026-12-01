mod common;

use serde_json::{Value, json};

use common::{ok, rig_with};

#[tokio::test]
async fn the_mobile_access_loads_unlinks_and_follows_the_account() {
    let rig = rig_with(None, Some("mine")).await;
    rig.backend.on(
        "GET",
        "/me/mobile",
        [
            ok(r#"{"available":true,"linked":true,"status":"active","plan":"mid","uqOptIn":false}"#),
            ok(r#"{"available":true,"linked":false}"#),
        ],
    );
    rig.backend.on("DELETE", "/auth/mobile", [ok("{}")]);
    rig.backend.on(
        "PUT",
        "/me/mobile/uq",
        [ok(r#"{"available":true,"linked":true,"status":"active","plan":"high_tier","uqOptIn":true}"#)],
    );

    rig.call("link.mobile_refresh", Value::Null).await;
    let loaded = rig.slice("link.mobile");
    assert_eq!(loaded["loaded"], true);
    assert_eq!(loaded["linked"], true);
    assert_eq!(loaded["uq"], "no_go_plus");
    rig.call("link.mobile_refresh", Value::Null).await;
    assert_eq!(rig.hits("GET", "/me/mobile").len(), 1);

    rig.call("link.mobile_set_uq", json!({ "opt_in": true }))
        .await;
    let chosen = rig.slice("link.mobile");
    assert_eq!(chosen["uqOptIn"], true);
    assert_eq!(chosen["uq"], "allowed");
    assert_eq!(
        serde_json::from_str::<Value>(&rig.hits("PUT", "/me/mobile/uq")[0].body).unwrap(),
        json!({ "optIn": true })
    );

    rig.call("link.mobile_unlink", Value::Null).await;
    assert_eq!(rig.hits("DELETE", "/auth/mobile").len(), 1);
    let unlinked = rig.slice("link.mobile");
    assert_eq!(unlinked["linked"], false);
    assert_eq!(unlinked["uq"], "not_linked");
    assert_eq!(unlinked["busy"], false);

    rig.auth.logout().await;
    let reset = rig
        .until("link.mobile", "reset", |view| view["loaded"] == false)
        .await;
    assert_eq!(reset["linked"], false);
}
