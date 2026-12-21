use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use common::{
    Harness, VideoReply, VideoServer, calm, seed_cached, track, vid, wait_now, wait_sync,
};
use sc_api::testing::Gate;
use sc_video::{SYNC_KEY, Timing, VideoSyncPhase, WallClock};
use serde_json::json;

#[tokio::test(start_paused = true)]
async fn sync_anchors_follow_play_pause_seek_track_change_and_drift() {
    let base = "http://127.0.0.1:45551";
    let url1 = format!("{base}/video/clip1.mp4");
    let url2 = format!("{base}/video/clip2.mp4");
    let h = Harness::build(base, Timing::default());
    seed_cached(&h, &url1);
    seed_cached(&h, &url2);

    let t1 = track(1, 180_000, vec![vid("clip", url1, 1_000, false)]);
    let t2 = track(2, 180_000, vec![vid("clip", url2, 0, false)]);
    h.player.play(t1.clone(), Some(vec![t1, t2]), None);
    h.player.set_clock(0.0, true);

    let s = wait_sync(&h.app, |s| {
        s.playing && s.track.as_deref() == Some("soundcloud:tracks:1")
    })
    .await;
    assert_eq!(s.phase, VideoSyncPhase::Active);
    assert!((s.position_s - 1.0).abs() < 1e-6);
    assert_eq!(s.rate, 1.0);
    let epoch1 = s.seek_epoch;

    tokio::time::advance(Duration::from_secs(5)).await;
    let ver_before = h.app.store().get(SYNC_KEY).unwrap().version;
    h.player.tick(5.0);
    tokio::task::yield_now().await;
    assert_eq!(h.app.store().get(SYNC_KEY).unwrap().version, ver_before);

    h.player.set_clock(5.25, true);
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
    assert_eq!(h.video.sync().seek_epoch, epoch1);

    h.player.set_clock(5.0, true);
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:1",
                "position_s": 5.7,
                "duration_s": 60.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    assert!((h.video.sync().rate - 1.05).abs() < 1e-6);
    assert_eq!(h.video.sync().seek_epoch, epoch1);

    h.player.set_rate(2.0);
    let sped = wait_sync(&h.app, |s| (s.rate - 2.0).abs() < 1e-6).await;
    assert_eq!(sped.seek_epoch, epoch1);
    h.player.set_rate(1.0);
    wait_sync(&h.app, |s| (s.rate - 1.0).abs() < 1e-6).await;

    h.player.set_clock(5.0, true);
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:1",
                "position_s": 1.0,
                "duration_s": 60.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    let jumped = h.video.sync();
    assert_eq!(jumped.seek_epoch, epoch1 + 1);
    assert!((jumped.position_s - 6.0).abs() < 1e-6);
    let epoch_jump = jumped.seek_epoch;

    h.player.seek(20.0);
    let sought = wait_sync(&h.app, |s| s.seek_epoch > epoch_jump).await;
    tokio::task::yield_now().await;
    tokio::task::yield_now().await;
    assert_eq!(h.video.sync().seek_epoch, epoch_jump + 1);
    assert!((sought.position_s - 21.0).abs() < 1e-6);

    h.player.pause();
    wait_sync(&h.app, |s| !s.playing).await;
    h.player.resume();
    let resumed = wait_sync(&h.app, |s| s.playing).await;

    let epoch_before_next = resumed.seek_epoch;
    h.player.next();
    h.player.set_clock(0.0, true);
    let next_s = wait_sync(&h.app, |s| {
        s.track.as_deref() == Some("soundcloud:tracks:2") && s.playing
    })
    .await;
    assert!(next_s.seek_epoch > epoch_before_next);
    assert!((next_s.position_s - 0.0).abs() < 1e-6);
}

#[tokio::test(start_paused = true)]
async fn loop_wrap_bumps_epoch_once_and_ended_clip_ignores_paused_drift() {
    let base = "http://127.0.0.1:45552";
    let loop_url = format!("{base}/video/loop.mp4");
    let clip_url = format!("{base}/video/short.mp4");
    let h = Harness::build(base, Timing::default());
    seed_cached(&h, &loop_url);
    seed_cached(&h, &clip_url);

    let t = track(3, 180_000, vec![vid("loop", loop_url, 0, true)]);
    h.player.play(t, None, None);
    h.player.set_clock(20.05, true);

    let s = wait_sync(&h.app, |s| s.playing).await;
    let start_epoch = s.seek_epoch;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:3",
                "position_s": 5.0,
                "duration_s": 10.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    let wrapped = h.video.sync();
    assert_eq!(wrapped.seek_epoch, start_epoch + 1);
    assert!((wrapped.position_s - 0.05).abs() < 1e-6);

    let ver = h.app.store().get(SYNC_KEY).unwrap().version;
    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:3",
                "position_s": 9.96,
                "duration_s": 10.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    assert_eq!(h.video.sync().seek_epoch, start_epoch + 1);
    assert_eq!(h.app.store().get(SYNC_KEY).unwrap().version, ver);

    let clip = track(4, 180_000, vec![vid("clip", clip_url, 0, false)]);
    h.player.play(clip, None, None);
    h.player.set_clock(10.0, true);
    wait_sync(&h.app, |s| {
        s.track.as_deref() == Some("soundcloud:tracks:4") && s.playing
    })
    .await;
    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:4",
                "position_s": 4.7,
                "duration_s": 5.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    let ended = wait_sync(&h.app, |s| s.phase == VideoSyncPhase::Ended).await;
    let ended_ver = h.app.store().get(SYNC_KEY).unwrap().version;
    let ended_epoch = ended.seek_epoch;

    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:4",
                "position_s": 4.6,
                "duration_s": 5.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    assert_eq!(h.video.sync().seek_epoch, ended_epoch);
    assert_eq!(h.app.store().get(SYNC_KEY).unwrap().version, ended_ver);
}

#[tokio::test(start_paused = true)]
async fn wall_clock_jump_between_anchors_does_not_shift_position() {
    let base = "http://127.0.0.1:45555";
    let url = format!("{base}/video/jump.mp4");
    let wall = Arc::new(AtomicU64::new(1_700_000_000_000));
    let wall_ref = wall.clone();
    let h = Harness::build_with(
        base,
        Timing::default(),
        WallClock::custom(move || wall_ref.load(Ordering::SeqCst)),
        None,
    );
    seed_cached(&h, &url);

    let t = track(5, 180_000, vec![vid("clip", url, 0, false)]);
    h.player.play(t, None, None);
    h.player.set_clock(0.0, true);
    let s1 = wait_sync(&h.app, |s| s.playing).await;
    assert_eq!(s1.at_ms, 1_700_000_000_000);
    assert!((s1.position_s - 0.0).abs() < 1e-6);

    wall.fetch_add(3_600_000, Ordering::SeqCst);
    tokio::time::advance(Duration::from_secs(5)).await;
    h.app
        .dispatch(
            "video.report",
            json!({
                "track": "soundcloud:tracks:5",
                "position_s": 0.0,
                "duration_s": 60.0,
                "ready": true,
                "buffering": false
            }),
        )
        .await
        .unwrap();
    let s2 = h.video.sync();
    assert_eq!(s2.at_ms, 1_700_003_600_000);
    assert!((s2.position_s - 5.0).abs() < 1e-6);
}

#[tokio::test]
async fn delayed_open_and_still_toggle_bump_seek_epoch() {
    let server = VideoServer::start().await;
    let gate = Gate::closed();
    let url = server.put(
        "delayed.mp4",
        VideoReply::HoldHeaders {
            data: vec![1; 64],
            gate: gate.clone(),
        },
    );
    let h = Harness::build(&server.base, calm());
    let t = track(6, 180_000, vec![vid("clip", url, 0, false)]);
    h.player.play(t, None, None);
    h.player.set_clock(3.0, true);

    wait_now(&h.app, |n| {
        n.track.as_deref() == Some("soundcloud:tracks:6")
    })
    .await;
    let before_open = h.video.sync().seek_epoch;

    gate.open();
    let opened = wait_sync(&h.app, |s| s.playing).await;
    assert!(opened.seek_epoch > before_open);
    assert!(opened.position_s >= 3.0);

    h.player.pause();
    let paused = wait_sync(&h.app, |s| !s.playing).await;
    let paused_epoch = paused.seek_epoch;
    let paused_pos = paused.position_s;

    h.app
        .dispatch("video.set_env", json!({ "reduced_motion": true }))
        .await
        .unwrap();
    let still_on = h.video.sync();
    assert_eq!(still_on.seek_epoch, paused_epoch + 1);
    assert_eq!(still_on.position_s, 0.0);

    h.app
        .dispatch("video.set_env", json!({ "reduced_motion": false }))
        .await
        .unwrap();
    let still_off = h.video.sync();
    assert_eq!(still_off.seek_epoch, paused_epoch + 2);
    assert!((still_off.position_s - paused_pos).abs() < 0.05);
}
