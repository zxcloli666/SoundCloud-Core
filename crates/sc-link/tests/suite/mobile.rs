use crate::common;

use serde_json::{Value, json};

use common::{ok, refused, rig_with};
use sc_api::testing::Gate;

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
    assert_eq!(chosen["uq_opt_in"], true);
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

const LINKED: &str =
    r#"{"available":true,"linked":true,"status":"active","plan":"high_tier","uqOptIn":false}"#;

#[tokio::test]
async fn the_uq_toggle_flips_at_once_and_stays_when_the_server_agrees() {
    let rig = rig_with(None, Some("mine")).await;
    let gate = Gate::closed();
    rig.backend.on("GET", "/me/mobile", [ok(LINKED)]);
    rig.backend.on(
        "PUT",
        "/me/mobile/uq",
        [ok(r#"{"available":true,"linked":true,"status":"active","plan":"high_tier","uqOptIn":true}"#)
            .until(&gate)],
    );
    rig.call("link.mobile_refresh", Value::Null).await;
    assert_eq!(rig.slice("link.mobile")["uq_opt_in"], false);

    let call = rig.call("link.mobile_set_uq", json!({ "opt_in": true }));
    let seen = async {
        let flipped = rig
            .until("link.mobile", "flip", |view| view["uq_opt_in"] == true)
            .await;
        assert_eq!(flipped["busy"], true);
        gate.open();
    };
    tokio::join!(call, seen);
    let done = rig.slice("link.mobile");
    assert_eq!(done["uq_opt_in"], true);
    assert_eq!(done["busy"], false);
}

#[tokio::test]
async fn a_failed_uq_put_shows_the_flip_then_rolls_back_and_refreshes() {
    let rig = rig_with(None, Some("mine")).await;
    let gate = Gate::closed();
    rig.backend.on("GET", "/me/mobile", [ok(LINKED)]);
    rig.backend.on(
        "PUT",
        "/me/mobile/uq",
        [refused(500, r#"{"message":"down"}"#).until(&gate)],
    );
    rig.call("link.mobile_refresh", Value::Null).await;

    let call = rig.call("link.mobile_set_uq", json!({ "opt_in": true }));
    let seen = async {
        let flipped = rig
            .until("link.mobile", "flip", |view| view["uq_opt_in"] == true)
            .await;
        assert_eq!(flipped["busy"], true);
        gate.open();
    };
    tokio::join!(call, seen);
    let done = rig.slice("link.mobile");
    assert_eq!(done["uq_opt_in"], false);
    assert_eq!(done["busy"], false);
    assert_eq!(rig.hits("PUT", "/me/mobile/uq").len(), 1);
    assert_eq!(rig.hits("GET", "/me/mobile").len(), 2);
}
