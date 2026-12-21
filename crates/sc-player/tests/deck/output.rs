use serde_json::json;
use std::time::Duration;

use crate::rig::{Rig, rig_outputs, shelf, until};

const OUTPUTS: [&str; 3] = ["speakers", "headset", "hdmi"];

fn output(rig: &Rig) -> serde_json::Value {
    rig.slice("player.output")
}

fn selected(rig: &Rig) -> serde_json::Value {
    output(rig)["selected"].clone()
}

fn default_of(rig: &Rig) -> String {
    let output = output(rig);
    let sink = output["devices"]
        .as_array()
        .unwrap()
        .iter()
        .find(|device| device["is_default"] == true)
        .unwrap();
    sink["name"].as_str().unwrap().to_owned()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_device_list_and_a_switch_go_through_rpc() {
    let rig = rig_outputs(shelf(&[]), &OUTPUTS).await;
    until("the first list", || {
        output(&rig)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    })
    .await;
    assert_eq!(selected(&rig), json!(null));
    assert_eq!(output(&rig)["devices"][0]["name"], "speakers");
    assert_eq!(output(&rig)["devices"][0]["is_default"], true);

    rig.app
        .dispatch("output.set", json!({ "device": "headset" }))
        .await
        .unwrap();
    assert_eq!(selected(&rig), json!("headset"));
    let listed = rig.app.dispatch("output.list", json!(null)).await.unwrap();
    assert_eq!(listed, output(&rig));

    rig.app
        .dispatch("output.set", json!({ "device": null }))
        .await
        .unwrap();
    assert_eq!(selected(&rig), json!(null));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_unknown_device_is_refused_and_the_choice_stays() {
    let rig = rig_outputs(shelf(&[]), &OUTPUTS).await;
    rig.app
        .dispatch("output.set", json!({ "device": "hdmi" }))
        .await
        .unwrap();
    let error = rig
        .app
        .dispatch("output.set", json!({ "device": "gone" }))
        .await
        .unwrap_err();
    assert_eq!(error.code, "output_failed");
    assert_eq!(selected(&rig), json!("hdmi"));

    rig.engine.simulate_default_output("headset").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(selected(&rig), json!("hdmi"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_slice_follows_the_system_default_until_a_device_is_pinned() {
    let rig = rig_outputs(shelf(&[]), &OUTPUTS).await;
    until("the first list", || {
        output(&rig)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    })
    .await;
    assert_eq!(default_of(&rig), "speakers");

    rig.engine.simulate_default_output("headset").await;
    until("the default moves", || default_of(&rig) == "headset").await;
    assert_eq!(selected(&rig), json!(null));

    rig.app
        .dispatch("output.set", json!({ "device": "hdmi" }))
        .await
        .unwrap();
    rig.engine.simulate_default_output("speakers").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(default_of(&rig), "headset");
    assert_eq!(selected(&rig), json!("hdmi"));

    rig.app
        .dispatch("output.set", json!({ "device": null }))
        .await
        .unwrap();
    rig.engine.simulate_default_output("headset").await;
    until("following again", || default_of(&rig) == "headset").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_choice_survives_a_restart_and_a_missing_device_falls_back() {
    let rig = rig_outputs(shelf(&[]), &OUTPUTS).await;
    rig.app
        .dispatch("output.set", json!({ "device": "headset" }))
        .await
        .unwrap();

    let rig = rig.reopen(&OUTPUTS).await;
    until("the saved device is active", || {
        selected(&rig) == json!("headset")
    })
    .await;

    let rig = rig.reopen(&["speakers", "hdmi"]).await;
    until("the list is there", || {
        output(&rig)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 2)
    })
    .await;
    assert_eq!(selected(&rig), json!(null));

    let rig = rig.reopen(&OUTPUTS).await;
    until("the saved device comes back", || {
        selected(&rig) == json!("headset")
    })
    .await;

    rig.app
        .dispatch("output.set", json!({ "device": null }))
        .await
        .unwrap();
    let rig = rig.reopen(&OUTPUTS).await;
    until("the list is there", || {
        output(&rig)["devices"]
            .as_array()
            .is_some_and(|d| d.len() == 3)
    })
    .await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(selected(&rig), json!(null));
}
