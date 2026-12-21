use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_app::Change;
use sc_player::{DECK_KEY, NOTICE_EVENT};
use serde_json::json;
use tokio::sync::watch;

use crate::rig::{HttpReply, build_rig, slice, song, start_server, until, wav};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn first_bytes_copy_race_plays_alt_upload_when_primary_stalls() {
    let (_stall_tx, stall_rx) = watch::channel(false);
    let clip = Arc::new(wav(2.0, 440.0, 0.25));
    let alt_track = json!({
        "id": 2,
        "urn": "soundcloud:tracks:2",
        "title": "Midnight City",
        "duration": 180_000,
        "playback_count": 500,
        "user": { "id": 20, "urn": "soundcloud:users:20", "username": "M83" }
    });
    let api = start_server(move |_, path, _, _| {
        if path == "/tracks" {
            return HttpReply::ok_json(
                json!({ "collection": [alt_track] })
                    .to_string()
                    .into_bytes(),
            );
        }
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            let id = if path.contains("tracks%3A2") || path.contains("tracks:2") {
                "2"
            } else {
                "1"
            };
            return HttpReply::redirect(format!("/audio/{id}"));
        }
        if path == "/audio/1" {
            return HttpReply {
                stall: Some(stall_rx.clone()),
                ..HttpReply::wav((*clip).clone())
            };
        }
        if path == "/audio/2" {
            return HttpReply::wav((*clip).clone());
        }
        HttpReply::not_found()
    })
    .await;

    let rig = build_rig(api, None, false, Duration::from_millis(180)).await;
    rig.player
        .play(song(1, "Midnight City", "M83", 180_000), None, None);

    until("alt upload wins the first-bytes copy race", || {
        let d = slice(&rig.app, DECK_KEY);
        d["file"] == "soundcloud:tracks:2" && d["copy"] == true && d["loading"] == false
    })
    .await;

    assert_eq!(
        rig.player.now().track.as_deref(),
        Some("soundcloud:tracks:1")
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn multi_host_stream_failover_falls_back_from_star_to_main_host() {
    let star_hits = Arc::new(AtomicUsize::new(0));
    let main_hits = Arc::new(AtomicUsize::new(0));
    let star_ref = star_hits.clone();
    let main_ref = main_hits.clone();
    let clip = Arc::new(wav(2.0, 440.0, 0.25));

    let star = start_server(move |_, path, _, _| {
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            star_ref.fetch_add(1, Ordering::SeqCst);
            return HttpReply {
                status: 503,
                ..HttpReply::ok_json(b"{}".to_vec())
            };
        }
        HttpReply::not_found()
    })
    .await;

    let api = start_server(move |_, path, query, _| {
        if path == "/me" {
            return HttpReply::ok_json(
                json!({
                    "id": 7,
                    "urn": "soundcloud:users:7",
                    "username": "star-listener",
                })
                .to_string()
                .into_bytes(),
            );
        }
        if path == "/me/subscription" {
            return HttpReply::ok_json(br#"{"premium":true}"#.to_vec());
        }
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            if query.contains("quality=hq") {
                main_ref.fetch_add(1, Ordering::SeqCst);
                return HttpReply::redirect("/audio/9".into());
            }
            return HttpReply::not_found();
        }
        if path == "/audio/9" {
            return HttpReply::wav((*clip).clone());
        }
        HttpReply::not_found()
    })
    .await;

    let rig = build_rig(api, Some(star), false, Duration::from_secs(60)).await;
    rig.auth.set_session("star-session").await.unwrap();
    until("star auth active", || rig.auth.premium()).await;

    rig.player
        .play(song(9, "Star Failover", "Artist", 120_000), None, None);

    until("track 9 plays from main after star 503", || {
        let d = slice(&rig.app, DECK_KEY);
        d["file"] == "soundcloud:tracks:9" && d["loading"] == false
    })
    .await;

    assert!(star_hits.load(Ordering::SeqCst) >= 1);
    assert!(main_hits.load(Ordering::SeqCst) >= 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn play_alt_uploads_setting_controls_fallback_for_blocked_track() {
    let search_hits = Arc::new(AtomicUsize::new(0));
    let search_ref = search_hits.clone();
    let clip = Arc::new(wav(2.0, 440.0, 0.25));
    let alt_track = json!({
        "id": 9_000_000_004_i64,
        "urn": "soundcloud:tracks:9000000004",
        "title": "Blocked Anthem",
        "duration": 180_000,
        "playback_count": 900,
        "user": { "id": 40, "urn": "soundcloud:users:40", "username": "Synthwave" }
    });

    let api = start_server(move |_, path, _, _| {
        if path == "/tracks" {
            search_ref.fetch_add(1, Ordering::SeqCst);
            return HttpReply::ok_json(
                json!({ "collection": [alt_track] })
                    .to_string()
                    .into_bytes(),
            );
        }
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            if path.contains("9000000004") {
                return HttpReply::redirect("/audio/4".into());
            }
            return HttpReply {
                status: 404,
                ..HttpReply::ok_json(br#"{"message":"No stream available"}"#.to_vec())
            };
        }
        if path == "/audio/4" {
            return HttpReply::wav((*clip).clone());
        }
        HttpReply::not_found()
    })
    .await;

    let rig = build_rig(api, None, false, Duration::from_millis(180)).await;
    let mut bus = rig.app.store().bus().subscribe();

    rig.app
        .dispatch("settings.patch", json!({ "play_alt_uploads": false }))
        .await
        .unwrap();
    rig.player.play(
        song(9_000_000_003, "Blocked Anthem", "Synthwave", 180_000),
        None,
        None,
    );

    let notice = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if let Ok(Change::Event(ev)) = bus.recv().await
                && &*ev.name == NOTICE_EVENT
            {
                return ev.payload;
            }
        }
    })
    .await
    .expect("expected noStream notice with playAltUploads off");
    assert_eq!(notice["kind"], "no_stream");
    assert_eq!(search_hits.load(Ordering::SeqCst), 0);

    rig.app
        .dispatch("settings.patch", json!({ "play_alt_uploads": true }))
        .await
        .unwrap();
    rig.player.play(
        song(9_000_000_003, "Blocked Anthem", "Synthwave", 180_000),
        None,
        None,
    );

    until("alt upload plays with playAltUploads on", || {
        let d = slice(&rig.app, DECK_KEY);
        d["file"] == "soundcloud:tracks:9000000004" && d["copy"] == true && d["loading"] == false
    })
    .await;
    assert_eq!(search_hits.load(Ordering::SeqCst), 1);
}
