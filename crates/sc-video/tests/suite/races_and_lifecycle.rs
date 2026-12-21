use crate::common;

use std::sync::Arc;

use common::{
    Harness, VideoReply, VideoServer, calm, read_body, serve_video, track, vid, wait_disk,
    wait_now, wait_sync,
};
use sc_api::testing::Gate;
use sc_video::{VideoHost, VideoStatus, WallClock, file_name};
use serde_json::json;

#[tokio::test]
async fn route_waits_for_ahead_headers_and_falls_back_after_commit() {
    let server = VideoServer::start().await;
    let payload: Vec<u8> = (0u8..80).collect();
    let gate = Gate::closed();
    let url = server.put(
        "ahead.mp4",
        VideoReply::HoldHeaders {
            data: payload.clone(),
            gate: gate.clone(),
        },
    );
    let h = Harness::build(&server.base, calm());
    let name = file_name(&url);

    h.app
        .dispatch("video.ahead", json!({ "url": url }))
        .await
        .unwrap();

    let app_clone = h.app.clone();
    let name_clone = name.clone();
    let req = tokio::spawn(async move {
        let resp = serve_video(&app_clone, &name_clone, None).await;
        assert_eq!(resp.status, 200);
        read_body(resp).await
    });
    tokio::task::yield_now().await;
    assert!(!req.is_finished());

    gate.open();
    assert_eq!(req.await.unwrap(), payload);

    let cache = h.video.cache();
    wait_disk(&cache, |dir| dir.join(&name).is_file()).await;
    let hits = server.hits("ahead.mp4");
    h.app
        .dispatch("video.fetch", json!({ "url": url }))
        .await
        .unwrap();
    assert_eq!(server.hits("ahead.mp4"), hits);
}

#[tokio::test]
async fn clear_waits_for_active_fill_and_protects_concurrent_fetch() {
    let server = VideoServer::start().await;
    let gate = Gate::closed();
    let old_url = server.put(
        "old.mp4",
        VideoReply::Chunked {
            first: vec![1; 32],
            second: vec![2; 32],
            gate: gate.clone(),
        },
    );
    let fresh_url = server.put("fresh.mp4", VideoReply::Bytes(vec![9; 64]));
    let h = Harness::build(&server.base, calm());

    h.app
        .dispatch("video.fetch", json!({ "url": old_url }))
        .await
        .unwrap();
    let clear_app = h.app.clone();
    let clearing = tokio::spawn(async move {
        clear_app
            .dispatch("video.cache_clear", json!(null))
            .await
            .unwrap()
    });
    gate.open();
    clearing.await.unwrap();

    let src: String = serde_json::from_value(
        h.app
            .dispatch("video.fetch", json!({ "url": fresh_url }))
            .await
            .unwrap(),
    )
    .unwrap();
    let fresh_name = src.strip_prefix("/m/video/").unwrap();
    let cache = h.video.cache();
    wait_disk(&cache, |dir| dir.join(fresh_name).is_file()).await;
    assert_eq!(h.video.cache_size().await.unwrap(), 64);
}

#[tokio::test]
async fn unwritable_cache_dir_fails_over_instead_of_wedging() {
    let server = VideoServer::start().await;
    let url = server.put("blocked.mp4", VideoReply::Bytes(vec![3; 32]));
    let blocker = tempfile::NamedTempFile::new().unwrap();
    let h = Harness::build_with(
        &server.base,
        calm(),
        WallClock::held(1_700_000_000_000),
        Some(blocker.path().to_path_buf()),
    );
    let t = track(40, 60_000, vec![vid("clip", url, 0, false)]);
    h.player.play(t, None, None);

    let now = wait_now(&h.app, |n| n.status == VideoStatus::Failed).await;
    assert!(now.src.is_none());
}

#[tokio::test]
async fn dropping_app_stops_background_tasks_and_releases_cache() {
    let server = VideoServer::start().await;
    let gate = Gate::closed();
    let url = server.put(
        "drop.mp4",
        VideoReply::Chunked {
            first: vec![1; 16],
            second: vec![2; 16],
            gate: gate.clone(),
        },
    );
    let h = Harness::build(&server.base, calm());
    h.app
        .dispatch("video.fetch", json!({ "url": url }))
        .await
        .unwrap();

    let weak_cache = Arc::downgrade(&h.video.cache());
    assert!(weak_cache.upgrade().is_some());
    drop(h);

    for _ in 0..50 {
        if weak_cache.upgrade().is_none() {
            break;
        }
        tokio::task::yield_now().await;
    }
    assert!(weak_cache.upgrade().is_none());
    gate.open();
}

#[tokio::test]
async fn concurrent_claims_and_reports_settle_on_latest_state() {
    let server = VideoServer::start().await;
    let url = server.put("race.mp4", VideoReply::Bytes(vec![5; 64]));
    let h = Harness::build(&server.base, calm());
    let t = track(50, 120_000, vec![vid("clip", url, 0, false)]);
    h.player.play(t, None, None);
    h.player.set_clock(0.0, true);
    wait_sync(&h.app, |s| s.playing).await;

    let a1 = h.app.clone();
    let a2 = h.app.clone();
    let a3 = h.app.clone();
    let (r1, r2, r3) = tokio::join!(
        async move {
            a1.dispatch("video.claim", json!({ "id": "s1", "host": "room" }))
                .await
                .unwrap()
        },
        async move {
            a2.dispatch("video.claim", json!({ "id": "s2", "host": "player-view" }))
                .await
                .unwrap()
        },
        async move {
            a3.dispatch(
                "video.report",
                json!({
                    "track": "soundcloud:tracks:50",
                    "position_s": 0.0,
                    "duration_s": 60.0,
                    "ready": true,
                    "buffering": false
                }),
            )
            .await
            .unwrap()
        },
    );
    let _ = (r1, r2, r3);
    let now = h.video.now();
    assert_eq!(now.owner.as_deref(), Some("s2"));
    assert_eq!(now.host, VideoHost::PlayerView);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn route_never_answers_404_while_a_fetched_video_commits() {
    let server = VideoServer::start().await;
    let h = Harness::build(&server.base, calm());
    for round in 0u8..200 {
        let payload = vec![round; 64];
        let url = server.put(
            &format!("commit-{round}.mp4"),
            VideoReply::Bytes(payload.clone()),
        );
        let src: String = serde_json::from_value(
            h.app
                .dispatch("video.fetch", json!({ "url": url }))
                .await
                .unwrap(),
        )
        .unwrap();
        let name = src.strip_prefix("/m/video/").unwrap().to_string();
        let resp = serve_video(&h.app, &name, None).await;
        assert_eq!(resp.status, 200, "round {round}");
        assert_eq!(read_body(resp).await, payload, "round {round}");
    }
}
