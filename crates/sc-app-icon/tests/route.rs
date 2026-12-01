mod common;

use std::collections::HashSet;

use common::Harness;
use sc_app_icon::{decode, preset_art, preset_ids};
use serde_json::json;
use tempfile::tempdir;

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.as_str())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_route_serves_the_current_icon_and_every_preset() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);

    let (status, headers, png) = h.serve("current").await;
    assert_eq!(status, 200);
    assert_eq!(header(&headers, "content-type"), Some("image/png"));
    assert_eq!(header(&headers, "cache-control"), Some("no-store"));
    assert_eq!(decode(&png).unwrap().dimensions(), (512, 512));
    assert_eq!(h.serve("").await.2, png);

    for id in preset_ids() {
        let (status, headers, body) = h.serve(&format!("{id}.webp")).await;
        assert_eq!(status, 200, "{id}");
        assert_eq!(header(&headers, "content-type"), Some("image/webp"));
        assert_eq!(body, preset_art(id).unwrap());
    }
    assert_eq!(h.serve("nope.webp").await.0, 404);
    assert_eq!(h.serve("ember.png").await.0, 404);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_current_route_follows_the_choice() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    let ember = h.serve("current").await.2;
    h.call("app_icon.set", json!({ "id": "mono" }))
        .await
        .unwrap();
    let mono = h.serve("current").await.2;
    assert_ne!(ember, mono);
    assert_eq!(h.icon.current_png().to_vec(), mono);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn typescript_has_the_slice_methods_and_unique_types() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    let ts = h.app.typescript();
    for name in [
        "app_icon.state",
        "app_icon.set",
        "app_icon.pick",
        "app_icon.reset",
        "AppIconState",
        "AppIconPreset",
        "AppIconTexts",
        "AppIconSet",
        "customAllowed",
    ] {
        assert!(ts.contains(name), "{name} is missing");
    }
    let mut seen = HashSet::new();
    for line in ts.lines().filter(|line| line.starts_with("export type ")) {
        let name = line.split_whitespace().nth(2).unwrap();
        assert!(seen.insert(name.to_owned()), "{name} is exported twice");
    }
}
