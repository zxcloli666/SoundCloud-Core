mod common;

use common::{Harness, write_legacy, write_picture};
use sc_app_icon::decode;
use serde_json::json;
use tempfile::tempdir;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_picked_picture_becomes_the_icon() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    let file = write_picture(dir.path(), "wide.png", 600, 400);
    h.picker.answer([file]);

    let state = h.call("app_icon.pick", json!(null)).await.unwrap();
    assert_eq!(state["choice"], "custom");
    assert_eq!(state["version"], 1);
    assert_eq!(h.settings.get().app_icon, "custom");
    let applied = h.driver.applied().pop().unwrap();
    assert_eq!(applied.preset, None);
    assert_eq!(applied.pixel, [255, 0, 0, 255]);
    assert_eq!(applied.size, 400);

    let (status, _, png) = h.serve("current").await;
    assert_eq!(status, 200);
    assert_eq!(png, std::fs::read(h.data.join("app-icon.png")).unwrap());
    assert_eq!(decode(&png).unwrap().dimensions(), (400, 400));
    let tray = h.icon.icon_rgba(64);
    assert_eq!((tray.width, tray.height), (64, 64));
    assert_eq!(tray.rgba.len(), 64 * 64 * 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_same_picture_twice_and_a_cancelled_dialog_change_nothing() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    let file = write_picture(dir.path(), "a.png", 64, 64);
    h.picker.answer([file.clone()]);
    h.picker.answer([file]);
    h.picker.cancel();

    h.call("app_icon.pick", json!(null)).await.unwrap();
    let applied = h.driver.applied().len();
    let again = h.call("app_icon.pick", json!(null)).await.unwrap();
    assert_eq!(again["version"], 1);
    let cancelled = h.call("app_icon.pick", json!(null)).await.unwrap();
    assert!(cancelled.is_null());
    assert_eq!(h.state()["version"], 1);
    assert_eq!(h.driver.applied().len(), applied);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_driver_without_custom_pictures_refuses_them() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), false);
    let file = write_picture(dir.path(), "a.png", 64, 64);
    h.picker.answer([file]);

    let error = h.call("app_icon.pick", json!(null)).await.unwrap_err();
    assert_eq!(error.code, "custom_unavailable");
    assert!(h.picker.asked().is_empty());
    assert_eq!(h.state()["customAllowed"], false);
    assert_eq!(h.state()["choice"], "ember");
    assert!(!h.data.join("app-icon.png").exists());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_broken_file_is_refused_in_the_language_of_the_app() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    let file = dir.path().join("note.png");
    std::fs::write(&file, b"not a picture").unwrap();
    h.picker.answer([file]);

    let error = h.call("app_icon.pick", json!(null)).await.unwrap_err();
    assert_eq!(error.code, "unsupported_format");
    assert_eq!(error.message, "Use a PNG, JPEG or WebP picture");
    assert_eq!(h.state()["choice"], "ember");

    let empty = dir.path().join("empty.png");
    std::fs::write(&empty, b"").unwrap();
    h.picker.answer([empty]);
    let error = h.call("app_icon.pick", json!(null)).await.unwrap_err();
    assert_eq!(error.code, "empty");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reset_and_a_preset_drop_the_custom_picture() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    let file = write_picture(dir.path(), "a.png", 64, 64);
    h.picker.answer([file.clone()]);
    h.picker.answer([file]);

    h.call("app_icon.pick", json!(null)).await.unwrap();
    let state = h.call("app_icon.reset", json!(null)).await.unwrap();
    assert_eq!(state["choice"], "ember");
    assert_eq!(state["version"], 2);
    assert!(!h.data.join("app-icon.png").exists());
    assert_eq!(h.driver.applied().last().unwrap().preset, Some("ember"));

    h.call("app_icon.pick", json!(null)).await.unwrap();
    h.call("app_icon.set", json!({ "id": "moon" }))
        .await
        .unwrap();
    assert!(!h.data.join("app-icon.png").exists());
    assert_eq!(h.settings.get().app_icon, "moon");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_custom_picture_comes_back_after_a_restart() {
    let dir = tempdir().unwrap();
    let h = Harness::start(dir.path(), true);
    let file = write_picture(dir.path(), "a.png", 64, 64);
    h.picker.answer([file]);
    h.call("app_icon.pick", json!(null)).await.unwrap();
    let (_, _, before) = h.serve("current").await;
    h.stop().await;

    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "custom");
    let applied = h.driver.applied().pop().unwrap();
    assert_eq!(applied.preset, None);
    assert_eq!(applied.pixel, [255, 0, 0, 255]);
    assert_eq!(h.serve("current").await.2, before);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_old_custom_file_is_kept_and_a_stale_one_is_removed() {
    let dir = tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("data")).unwrap();
    write_picture(&dir.path().join("data"), "app-icon.png", 32, 32);
    let h = Harness::start(dir.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "custom");
    assert_eq!(h.settings.get().app_icon, "custom");

    let other = tempdir().unwrap();
    write_legacy(other.path(), json!({ "appIcon": "vinyl" }));
    write_picture(&other.path().join("data"), "app-icon.png", 32, 32);
    let h = Harness::start(other.path(), true);
    h.driver.wait(1).await;
    assert_eq!(h.state()["choice"], "vinyl");
    assert!(!h.data.join("app-icon.png").exists());
}
