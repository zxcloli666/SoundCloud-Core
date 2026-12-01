mod common;

use std::time::Duration;

use common::{
    Harness, VideoReply, VideoServer, seed_cached, track, vid, wait_disk, wait_now, wait_sync,
};
use sc_app::WindowState;
use sc_settings::VideoKind;
use sc_video::{NOW_KEY, Timing, VideoFit, VideoHost, VideoStatus, VideoSyncPhase, file_name};
use serde_json::json;

#[tokio::test(start_paused = true)]
async fn curtain_claims_clip_offset_window_visibility_and_place_switch() {
    let base = "http://127.0.0.1:45553";
    let url = format!("{base}/video/offset.mp4");
    let h = Harness::build(base, Timing::default());
    seed_cached(&h, &url);

    h.app
        .dispatch("settings.patch", json!({ "videoCoverOpacity": 0.25 }))
        .await
        .unwrap();
    let t = track(4, 180_000, vec![vid("clip", url, -2_000, false)]);
    h.player.play(t, None, None);
    h.player.set_clock(0.0, true);

    let s = wait_sync(&h.app, |s| {
        s.track.as_deref() == Some("soundcloud:tracks:4")
    })
    .await;
    assert_eq!(s.phase, VideoSyncPhase::Waiting);
    assert!(!s.playing);
    assert!(!h.video.now().curtain.shown);

    tokio::time::advance(Duration::from_millis(2_010)).await;
    wait_sync(&h.app, |s| s.phase == VideoSyncPhase::Active && s.playing).await;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:4",
                "positionS": 0.0,
                "durationS": 5.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    assert!(h.video.now().curtain.shown);
    assert!(!h.video.now().curtain.opaque);

    tokio::time::advance(Duration::from_millis(310)).await;
    let now = wait_now(&h.app, |n| n.curtain.opaque).await;
    assert_eq!(now.curtain.cover_opacity, 0.25);

    h.app
        .dispatch("settings.patch", json!({ "videoPlace": "cover" }))
        .await
        .unwrap();
    let switched = wait_now(&h.app, |n| n.host == VideoHost::PlayerCover).await;
    assert!(!switched.curtain.shown);
    assert!(!switched.curtain.opaque);
    assert_eq!(switched.curtain.fade_ms, 0);

    let now_ver = h.app.store().get(NOW_KEY).unwrap().version;
    h.app
        .dispatch("settings.patch", json!({ "autoplay": false }))
        .await
        .unwrap();
    tokio::task::yield_now().await;
    assert_eq!(h.app.store().get(NOW_KEY).unwrap().version, now_ver);

    h.app
        .dispatch(
            "video.claim",
            json!({ "id": "bg", "host": "player-background" }),
        )
        .await
        .unwrap();
    h.app
        .dispatch(
            "video.claim",
            json!({ "id": "modal", "host": "player-view" }),
        )
        .await
        .unwrap();
    let now = h.video.now();
    assert_eq!(now.owner.as_deref(), Some("modal"));
    assert_eq!(now.host, VideoHost::PlayerView);
    assert_eq!(now.fit, VideoFit::Contain);

    h.app
        .dispatch("video.release", json!({ "id": "modal" }))
        .await
        .unwrap();
    assert_eq!(h.video.now().owner.as_deref(), Some("bg"));
    assert_eq!(h.video.now().fit, VideoFit::Cover);

    h.app.window().set(WindowState {
        visible: false,
        focused: false,
        fullscreen: false,
    });
    let hidden = wait_sync(&h.app, |s| !s.playing).await;
    h.app.window().set(WindowState {
        visible: true,
        focused: true,
        fullscreen: false,
    });
    let shown = wait_sync(&h.app, |s| s.playing).await;
    assert!(shown.seek_epoch > hidden.seek_epoch);
}

#[tokio::test(start_paused = true)]
async fn clip_end_holds_curtain_and_stall_triggers_without_report_or_after_resume() {
    let base = "http://127.0.0.1:45554";
    let clip_url = format!("{base}/video/short.mp4");
    let loop_url = format!("{base}/video/backup.mp4");
    let gen_url = format!("{base}/video/gen.mp4");
    let h = Harness::build(base, Timing::default());
    seed_cached(&h, &clip_url);
    seed_cached(&h, &loop_url);
    seed_cached(&h, &gen_url);

    let t = track(
        5,
        120_000,
        vec![
            vid("clip", clip_url, 0, false),
            vid("loop", loop_url, 0, true),
            vid("generated", gen_url, 0, true),
        ],
    );
    h.player.play(t, None, None);
    h.player.set_clock(0.0, true);
    wait_sync(&h.app, |s| s.playing).await;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:5",
                "positionS": 0.0,
                "durationS": 5.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    tokio::time::advance(Duration::from_millis(5_010)).await;
    wait_sync(&h.app, |s| s.phase == VideoSyncPhase::Ended).await;
    assert!(h.video.now().curtain.shown);
    tokio::time::advance(Duration::from_millis(1_510)).await;
    wait_now(&h.app, |n| !n.curtain.shown).await;

    h.player.seek(0.0);
    h.player.pause();
    wait_sync(&h.app, |s| !s.playing).await;
    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:5",
                "positionS": 0.0,
                "durationS": 60.0,
                "ready": false,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    tokio::time::advance(Duration::from_secs(40)).await;
    assert_eq!(h.video.now().kind, Some(VideoKind::Clip));

    h.player.resume();
    wait_sync(&h.app, |s| s.playing).await;
    tokio::time::advance(Duration::from_secs(31)).await;
    wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Loop) && n.src.is_some()
    })
    .await;

    tokio::time::advance(Duration::from_secs(31)).await;
    let final_fallback = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Generated) && n.src.is_some()
    })
    .await;
    assert_eq!(final_fallback.kind, Some(VideoKind::Generated));
}

#[tokio::test(start_paused = true)]
async fn delayed_prefetch_triggers_when_track_enters_lookahead_window() {
    let server = VideoServer::start().await;
    let url1 = server.put("long1.mp4", VideoReply::Bytes(vec![1; 64]));
    let url2 = server.put("long2.mp4", VideoReply::Bytes(vec![2; 64]));
    let h = Harness::build(&server.base, Timing::default());
    seed_cached(&h, &url1);

    let t1 = track(30, 60_000, vec![vid("clip", url1, 0, false)]);
    let t2 = track(31, 60_000, vec![vid("loop", url2.clone(), 0, true)]);
    h.player.play(t1.clone(), Some(vec![t1, t2]), None);
    h.player.set_clock(0.0, true);
    wait_sync(&h.app, |s| s.playing).await;

    let cache = h.video.cache();
    let name2 = file_name(&url2);
    assert!(!cache.dir().join(&name2).exists());
    assert_eq!(server.hits("long2.mp4"), 0);

    tokio::time::advance(Duration::from_secs(31)).await;
    wait_disk(&cache, |dir| dir.join(&name2).is_file()).await;
    assert!(cache.dir().join(&name2).is_file());
    assert_eq!(server.hits("long2.mp4"), 1);
}

#[tokio::test]
async fn typescript_exports_without_duplicate_names() {
    let server = VideoServer::start().await;
    let _ = server.put("ts.mp4", VideoReply::Bytes(vec![0; 16]));
    let h = Harness::build(&server.base, Timing::default());
    let ts = h.app.typescript();
    assert!(ts.contains("\"video.now\": VideoNow;"));
    assert!(ts.contains("\"video.sync\": VideoSync;"));
    assert!(ts.contains("\"video.fetch\""));
    assert!(ts.contains("\"video.report\""));
    assert_eq!(h.video.now().status, VideoStatus::None);
}
