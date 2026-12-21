use crate::common;

use common::{Harness, wait_change, write_legacy};
use sc_app_icon::{DEFAULT, preset_ids};
use serde_json::json;
use tempfile::tempdir;

#[tokio::test]
async fn a_fresh_start_shows_ember_and_applies_it() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    let state = h.state();
    assert_eq!(state["choice"], DEFAULT);
    assert_eq!(state["version"], 0);
    assert_eq!(state["custom_allowed"], true);
    let ids: Vec<_> = state["presets"]
        .as_array()
        .unwrap()
        .iter()
        .map(|preset| preset["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ids, preset_ids().collect::<Vec<_>>());
    assert_eq!(ids.len(), 23);
    assert_eq!(state["presets"][0]["name"], "Ember");
    assert_eq!(state["texts"]["title"], "App icon");
    let applied = h.driver.applied();
    assert_eq!(applied.len(), 1);
    assert_eq!(applied[0].preset, Some("ember"));
    assert_eq!(applied[0].size, 512);
    assert_eq!(h.settings.get().app_icon, "ember");
}

#[tokio::test]
async fn choosing_a_preset_applies_it_once() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;

    let state = h
        .call("app_icon.set", json!({ "id": "vinyl" }))
        .await
        .unwrap();
    assert_eq!(state["choice"], "vinyl");
    assert_eq!(state["version"], 1);
    assert_eq!(h.state(), state);
    assert_eq!(h.settings.get().app_icon, "vinyl");
    assert_eq!(h.driver.applied().last().unwrap().preset, Some("vinyl"));

    let again = h
        .call("app_icon.set", json!({ "id": "vinyl" }))
        .await
        .unwrap();
    assert_eq!(again["version"], 1);
    assert_eq!(h.driver.applied().len(), 2);
}

#[tokio::test]
async fn the_old_app_icon_value_is_carried_over() {
    let dir = tempdir().unwrap();
    write_legacy(dir.path(), json!({ "appIcon": "vinyl" }));
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "vinyl");
    assert_eq!(h.driver.applied()[0].preset, Some("vinyl"));
}

#[tokio::test]
async fn an_unknown_id_falls_back_to_ember() {
    let dir = tempdir().unwrap();
    write_legacy(dir.path(), json!({ "appIcon": "bogus" }));
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "ember");
    assert_eq!(h.settings.get().app_icon, "ember");

    let mut changes = h.app.store().bus().subscribe();
    h.call("settings.patch", json!({ "app_icon": "other" }))
        .await
        .unwrap();
    wait_change(&mut changes, "settings.core", |value| {
        value["app_icon"] == "ember"
    })
    .await;
    assert_eq!(h.state()["choice"], "ember");
    assert_eq!(h.state()["version"], 0);

    let error = h
        .call("app_icon.set", json!({ "id": "other" }))
        .await
        .unwrap_err();
    assert_eq!(error.code, "unknown_preset");
}

#[tokio::test]
async fn a_preset_comes_back_after_a_restart() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.call("app_icon.set", json!({ "id": "gold" }))
        .await
        .unwrap();
    h.stop().await;

    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "gold");
    assert_eq!(h.driver.applied()[0].preset, Some("gold"));
}

#[tokio::test]
async fn names_follow_the_language_and_only_visible_changes_reach_the_slice() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    let mut changes = h.app.store().bus().subscribe();

    h.call("settings.patch", json!({ "hover_preload": false }))
        .await
        .unwrap();
    h.call("settings.patch", json!({ "language": "ru" }))
        .await
        .unwrap();
    wait_change(&mut changes, "app_icon.state", |value| {
        value["texts"]["title"] == "Иконка приложения"
    })
    .await;
    assert_eq!(h.state()["presets"][0]["name"], "Уголёк");
    assert_eq!(h.state()["version"], 0);
    assert_eq!(h.driver.applied().len(), 1);

    let error = h
        .call("app_icon.set", json!({ "id": "other" }))
        .await
        .unwrap_err();
    assert_eq!(error.message, "Такой иконки нет");
}

#[tokio::test]
async fn driver_apply_failure_preserves_state_and_reports_persistence() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["persistence"], "persistent");

    h.driver.fail_next("shortcut locked");
    let error = h
        .call("app_icon.set", json!({ "id": "vinyl" }))
        .await
        .unwrap_err();
    assert_eq!(error.code, "apply_failed");
    assert_eq!(h.state()["choice"], "ember");
    assert_eq!(h.settings.get().app_icon, "ember");

    h.driver
        .set_persistence(sc_app_icon::AppIconPersistence::RuntimeOnly);
    let state = h
        .call("app_icon.set", json!({ "id": "vinyl" }))
        .await
        .unwrap();
    assert_eq!(state["choice"], "vinyl");
    assert_eq!(state["persistence"], "runtime_only");
}
