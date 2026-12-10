use crate::common;

use std::time::Duration;

use common::{VideoReply, VideoServer, calm, track, vid, wait_now, wait_sync};
use sc_api::Api;
use sc_api::testing::{app_builder, endpoints, net};
use sc_player::{PREVIEW_KEY, PlayerPreview, PlayerPreviewKind, PlayerPreviewPhase, Timing as PT};
use sc_store::Store;
use sc_video::{Deps, SourceRule, VideoHost, VideoStatus, VideoSyncPhase, WallClock};
use serde_json::json;

#[tokio::test]
async fn moments_host_follows_preview_channel_and_releases_back_to_player() {
    let server = VideoServer::start().await;
    let main_url = server.put("main.mp4", VideoReply::Bytes(vec![1; 64]));
    let moment_url = server.put("moment.mp4", VideoReply::Bytes(vec![2; 64]));
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(dir.path().join("data"), tokio::runtime::Handle::current())
        .with_throttle(Duration::ZERO);
    let net = net(dir.path());
    let mut builder = app_builder(dir.path());
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let api = Api::new(
        net.clone(),
        endpoints(&server.base, &server.base, &server.base),
    );
    sc_api::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, PT::default()).unwrap();

    let main_track = track(1, 120_000, vec![vid("clip", main_url.clone(), 0, false)]);
    let moment_track = track(2, 180_000, vec![vid("loop", moment_url.clone(), 0, true)]);
    let tracks = builder.family("track:");
    tracks.set(
        "soundcloud:tracks:2",
        serde_json::to_value(&moment_track).unwrap(),
    );
    let preview_slice = builder.slice(PREVIEW_KEY, PlayerPreview::default());

    let mut deps = Deps::new(net, player.clone(), settings);
    deps.source = SourceRule::Origin(server.base.clone());
    deps.timing = calm();
    deps.clock = WallClock::held(1_700_000_000_000);
    sc_video::register(&mut builder, deps);
    let app = builder.build();

    player.play(main_track, None, None);
    let now = wait_now(&app, |n| {
        n.track.as_deref() == Some("soundcloud:tracks:1") && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);

    app.dispatch("video.claim", json!({ "id": "m1", "host": "moments" }))
        .await
        .unwrap();
    let now = wait_now(&app, |n| n.host == VideoHost::Moments && n.track.is_none()).await;
    assert_eq!(now.owner.as_deref(), Some("m1"));

    preview_slice.set(PlayerPreview {
        urn: Some("soundcloud:tracks:2".into()),
        kind: Some(PlayerPreviewKind::Moment),
        phase: PlayerPreviewPhase::Playing,
        pos: 42_000,
        at: 1_700_000_000_000,
        end_ms: Some(57_000),
    });
    let now = wait_now(&app, |n| {
        n.host == VideoHost::Moments
            && n.track.as_deref() == Some("soundcloud:tracks:2")
            && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);
    assert!(now.r#loop);
    let sync = wait_sync(&app, |s| {
        s.track.as_deref() == Some("soundcloud:tracks:2")
            && s.phase == VideoSyncPhase::Active
            && s.playing
    })
    .await;
    assert!(sync.position_s >= 42.0);

    app.dispatch("video.release", json!({ "id": "m1" }))
        .await
        .unwrap();
    let now = wait_now(&app, |n| {
        n.host != VideoHost::Moments
            && n.track.as_deref() == Some("soundcloud:tracks:1")
            && n.src.is_some()
    })
    .await;
    assert_eq!(now.status, VideoStatus::Ready);
}
