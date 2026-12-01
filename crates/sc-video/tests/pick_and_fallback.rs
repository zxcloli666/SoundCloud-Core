mod common;

use common::{Harness, VideoReply, VideoServer, track, vid, wait_now};
use sc_settings::VideoKind;
use sc_video::{Timing, VideoStatus};
use serde_json::json;

#[tokio::test]
async fn pick_order_toggles_disabled_and_failure_fallback() {
    let server = VideoServer::start().await;
    let clip_url = server.put("clip.mp4", VideoReply::Bytes(vec![1; 64]));
    let loop_url = server.put("loop.mp4", VideoReply::Bytes(vec![2; 64]));
    let gen_url = server.put("gen.mp4", VideoReply::Bytes(vec![3; 64]));
    let h = Harness::build(&server.base, Timing::default());

    let t = track(
        1,
        120_000,
        vec![
            vid("generated", gen_url.clone(), 0, true),
            vid("loop", loop_url.clone(), 0, true),
            vid("clip", clip_url.clone(), 0, false),
        ],
    );
    h.player.play(t, None, None);

    let now = wait_now(&h.app, |n| n.src.is_some()).await;
    assert_eq!(now.kind, Some(VideoKind::Clip));
    assert_eq!(now.status, VideoStatus::Ready);
    assert!(!now.r#loop);

    h.app
        .dispatch(
            "settings.patch",
            json!({ "videoOrder": ["generated", "loop", "clip"] }),
        )
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Generated) && n.src.is_some()
    })
    .await;
    assert!(now.r#loop);

    h.app
        .dispatch("settings.patch", json!({ "videoOff": ["generated"] }))
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Loop) && n.src.is_some()
    })
    .await;
    assert_eq!(now.kind, Some(VideoKind::Loop));

    h.app
        .dispatch(
            "video.media_error",
            json!({ "track": "soundcloud:tracks:1", "reason": "decode" }),
        )
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Clip) && n.src.is_some()
    })
    .await;
    assert_eq!(now.kind, Some(VideoKind::Clip));

    h.app
        .dispatch("settings.patch", json!({ "videoEnabled": false }))
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| n.status == VideoStatus::Off).await;
    assert!(now.src.is_none());
    assert!(now.kind.is_none());

    h.app
        .dispatch("settings.patch", json!({ "videoEnabled": true }))
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Loop) && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);

    h.app
        .dispatch("video.set_env", json!({ "h264": false }))
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| n.status == VideoStatus::NoCodec).await;
    assert!(now.src.is_none());
}

#[tokio::test]
async fn fetch_404_falls_back_to_next_kind_and_all_failed_reports_failed() {
    let server = VideoServer::start().await;
    let broken = server.put("broken.mp4", VideoReply::Status(404));
    let good = server.put("good.mp4", VideoReply::Bytes(vec![7; 32]));
    let h = Harness::build(&server.base, Timing::default());

    let t = track(
        2,
        60_000,
        vec![
            vid("clip", broken.clone(), 0, false),
            vid("loop", good, 0, true),
        ],
    );
    h.player.play(t, None, None);

    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Loop) && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);

    h.app
        .dispatch(
            "video.media_error",
            json!({ "track": "soundcloud:tracks:2", "reason": "corrupt" }),
        )
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| n.status == VideoStatus::Failed).await;
    assert!(now.src.is_none());

    server.put("broken.mp4", VideoReply::Bytes(vec![9; 32]));
    h.app
        .dispatch("video.retry", json!({ "track": "soundcloud:tracks:2" }))
        .await
        .unwrap();
    let now = wait_now(&h.app, |n| {
        n.kind == Some(VideoKind::Clip) && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);
}
