use std::time::Duration;

use sc_app::Change;
use sc_cache::{Ask, Priority};
use sc_rpc::RpcError;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

use crate::rig::{Rig, rig, shelf, track, until, urn};
use crate::server::wav;

fn tracks() -> crate::rig::Shelf {
    shelf(&[
        (1, 30.0),
        (2, 8.0),
        (3, 8.0),
        (4, 8.0),
        (5, 8.0),
        (6, 8.0),
        (7, 8.0),
    ])
}

async fn play(rig: &Rig, id: i64, kind: &str, extra: Value) -> Result<Value, RpcError> {
    let mut args = json!({ "urn": urn(id), "kind": kind });
    args.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    rig.app.dispatch("preview.play", args).await
}

async fn call(rig: &Rig, method: &str, args: Value) {
    rig.app.dispatch(method, args).await.unwrap();
}

fn view(rig: &Rig) -> Value {
    rig.slice("player.preview")
}

fn phase(rig: &Rig) -> Value {
    view(rig)["phase"].clone()
}

fn main_playing(rig: &Rig) -> bool {
    rig.slice("player.now")["playing"] == true
}

async fn cached(rig: &Rig, id: i64) {
    let ask = Ask::default();
    rig.cache
        .ensure(&urn(id), &ask, Priority::Playback)
        .await
        .unwrap();
}

fn ended(changes: &mut Receiver<Change>) -> Vec<Value> {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter_map(|change| match change {
            Change::Event(event) if &*event.name == "player.preview_ended" => {
                Some(Value::clone(&event.payload))
            }
            _ => None,
        })
        .collect()
}

async fn playing_main(rig: &Rig) {
    rig.sign_in().await;
    rig.play(&[track(1, 30.0)]);
    until("the main track plays", || rig.playing_file(1)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hover_preview_plays_a_cached_track_and_reports_its_end() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;
    cached(&rig, 2).await;
    let mut changes = rig.app.store().bus().subscribe();

    let started = play(
        &rig,
        2,
        "hover",
        json!({ "start_ms": 1000, "end_ms": 1600 }),
    )
    .await
    .unwrap();
    assert_eq!(started["start_ms"], 1000);
    assert_eq!(phase(&rig), "playing");
    assert_eq!(view(&rig)["urn"], urn(2));
    assert_eq!(view(&rig)["kind"], "hover");
    assert_eq!(view(&rig)["end_ms"], 1600);

    until("the preview ends", || phase(&rig) == "idle").await;
    until("the end event", || !ended(&mut changes).is_empty()).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pause_resume_and_stop_drive_the_slice() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;

    play(&rig, 2, "moment", json!({ "start_ms": 500 }))
        .await
        .unwrap();
    assert_eq!(phase(&rig), "playing");
    assert_eq!(view(&rig)["kind"], "moment");

    call(&rig, "preview.pause", json!({ "paused": true })).await;
    assert_eq!(phase(&rig), "paused");
    let held = view(&rig)["pos"].as_u64().unwrap();
    assert!(held >= 500);
    call(&rig, "preview.pause", json!({ "paused": false })).await;
    assert_eq!(phase(&rig), "playing");

    call(&rig, "preview.set_volume", json!({ "volume": 0.2 })).await;
    call(&rig, "preview.stop", json!({ "fade_ms": 0 })).await;
    assert_eq!(phase(&rig), "idle");
    assert_eq!(view(&rig)["urn"], Value::Null);
    assert!(rig.engine.preview().position_ms().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_track_with_only_a_short_snip_is_never_previewed() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;
    let file = rig
        .app
        .config()
        .cache_dir
        .join("audio")
        .join("soundcloud_tracks_3.audio");
    std::fs::write(&file, wav(1.0)).unwrap();
    std::fs::write(
        format!("{}.meta.json", file.display()),
        r#"{"quality":"sq","expected_duration_ms":30000,"duration_ms":30000}"#,
    )
    .unwrap();
    assert!(rig.cache.get_cache_entry(&urn(3)).unwrap().accepted_short);

    for kind in ["hover", "moment"] {
        let error = play(&rig, 3, kind, json!({})).await.unwrap_err();
        assert_eq!(error.code, "preview_snip");
        assert_eq!(phase(&rig), "idle");
    }
    assert!(rig.engine.preview().position_ms().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_hover_waits_for_the_playing_track_unless_the_setting_allows_it() {
    let rig = rig(tracks()).await;
    playing_main(&rig).await;

    let error = play(&rig, 2, "hover", json!({})).await.unwrap_err();
    assert_eq!(error.code, "preview_busy");
    assert!(main_playing(&rig));
    assert_eq!(phase(&rig), "idle");

    rig.settings(json!({ "hover_preview_during_playback": true }))
        .await;
    let same = play(&rig, 1, "hover", json!({})).await.unwrap_err();
    assert_eq!(same.code, "preview_busy");

    play(&rig, 2, "hover", json!({})).await.unwrap();
    assert_eq!(phase(&rig), "playing");
    assert!(!main_playing(&rig));
    assert!(rig.cache.is_cached(&urn(2)));

    call(
        &rig,
        "preview.stop",
        json!({ "fade_ms": 0, "kind": "hover" }),
    )
    .await;
    assert_eq!(phase(&rig), "idle");
    until("the main track comes back", || main_playing(&rig)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_moment_holds_the_channel_and_gives_the_track_back_on_stop() {
    let rig = rig(tracks()).await;
    playing_main(&rig).await;

    play(&rig, 2, "moment", json!({})).await.unwrap();
    assert!(!main_playing(&rig));

    let error = play(&rig, 3, "hover", json!({})).await.unwrap_err();
    assert_eq!(error.code, "preview_busy");
    call(
        &rig,
        "preview.stop",
        json!({ "fade_ms": 0, "kind": "hover" }),
    )
    .await;
    assert_eq!(phase(&rig), "playing");
    assert_eq!(view(&rig)["kind"], "moment");

    call(
        &rig,
        "preview.stop",
        json!({ "fade_ms": 0, "kind": "moment" }),
    )
    .await;
    assert_eq!(phase(&rig), "idle");
    assert!(main_playing(&rig));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_main_track_starting_stops_a_hover_and_pauses_a_moment() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;

    play(&rig, 2, "hover", json!({})).await.unwrap();
    rig.play(&[track(1, 30.0)]);
    until("the hover is gone", || phase(&rig) == "idle").await;
    until("the main track plays", || rig.playing_file(1)).await;

    rig.player.pause();
    play(&rig, 3, "moment", json!({})).await.unwrap();
    rig.player.resume();
    until("the moment pauses", || phase(&rig) == "paused").await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_track_hands_the_moment_over_without_resuming_the_old_one() {
    let rig = rig(tracks()).await;
    playing_main(&rig).await;
    play(&rig, 2, "moment", json!({})).await.unwrap();
    assert!(!main_playing(&rig));

    rig.player.play(track(4, 8.0), None, None);
    until("the moment is handed off", || phase(&rig) == "idle").await;
    until("track 4 plays", || rig.playing_file(4)).await;
    assert_eq!(rig.current(), Some(4));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn hover_preload_decides_what_a_hover_may_fetch() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;
    rig.prefs.send_modify(|prefs| prefs.hover_preload = false);

    let entries = |id: i64| json!({ "entries": [{ "urn": urn(id) }], "hover": true });
    call(&rig, "cache.preload", entries(5)).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!rig.cache.is_cached(&urn(5)));

    let error = play(&rig, 5, "hover", json!({})).await.unwrap_err();
    assert_eq!(error.code, "preview_uncached");
    assert!(!rig.cache.is_cached(&urn(5)));

    call(
        &rig,
        "cache.preload",
        json!({ "entries": [{ "urn": urn(6) }] }),
    )
    .await;
    until("a plain preload still caches", || {
        rig.cache.is_cached(&urn(6))
    })
    .await;
    play(&rig, 6, "hover", json!({})).await.unwrap();
    assert_eq!(phase(&rig), "playing");
    call(&rig, "preview.stop", json!({ "fade_ms": 0 })).await;

    rig.prefs.send_modify(|prefs| prefs.hover_preload = true);
    call(&rig, "cache.preload", entries(5)).await;
    until("a hover preload caches", || rig.cache.is_cached(&urn(5))).await;
    play(&rig, 7, "hover", json!({})).await.unwrap();
    assert!(rig.cache.is_cached(&urn(7)));
    assert_eq!(phase(&rig), "playing");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cache_that_is_off_never_preloads_on_hover() {
    let rig = rig(tracks()).await;
    rig.sign_in().await;
    rig.prefs
        .send_modify(|prefs| prefs.audio_limit_mb = sc_cache::AUDIO_CACHE_OFF);
    call(
        &rig,
        "cache.preload",
        json!({ "entries": [{ "urn": urn(5) }], "hover": true }),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!rig.cache.is_cached(&urn(5)));
}
