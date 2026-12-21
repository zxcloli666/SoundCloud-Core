use crate::common;

use std::time::Duration;

use common::{
    Harness, VideoReply, VideoServer, calm, header, read_body, serve_video, track, vid, wait_disk,
    wait_now,
};
use sc_api::testing::Gate;
use sc_settings::VideoKind;
use sc_video::{FetchTiming, Timing, VideoStatus, file_name};
use serde_json::json;

#[tokio::test]
async fn route_serves_200_206_416_404_and_streams_in_flight_bytes() {
    let server = VideoServer::start().await;
    let payload: Vec<u8> = (0u8..100).collect();
    let gate = Gate::closed();
    let url = server.put(
        "stream.mp4",
        VideoReply::Chunked {
            first: payload[..40].to_vec(),
            second: payload[40..].to_vec(),
            gate: gate.clone(),
        },
    );
    let h = Harness::build(&server.base, calm());

    let src: String = serde_json::from_value(
        h.app
            .dispatch("video.fetch", json!({ "url": url }))
            .await
            .unwrap(),
    )
    .unwrap();
    let name = src.strip_prefix("/m/video/").unwrap().to_string();

    let app_clone = h.app.clone();
    let name_clone = name.clone();
    let partial_task = tokio::spawn(async move {
        let resp = serve_video(&app_clone, &name_clone, Some("bytes=30-59")).await;
        assert_eq!(resp.status, 206);
        assert_eq!(header(&resp, "content-range"), Some("bytes 30-59/100"));
        assert_eq!(header(&resp, "accept-ranges"), Some("bytes"));
        assert_eq!(header(&resp, "content-type"), Some("video/mp4"));
        assert_eq!(header(&resp, "x-content-type-options"), Some("nosniff"));
        assert_eq!(header(&resp, "cache-control"), Some("no-store"));
        assert_eq!(header(&resp, "access-control-allow-origin"), None);
        read_body(resp).await
    });

    gate.open();
    let got = partial_task.await.unwrap();
    assert_eq!(got, &payload[30..60]);

    let whole = serve_video(&h.app, &name, None).await;
    assert_eq!(whole.status, 200);
    assert_eq!(header(&whole, "content-length"), Some("100"));
    assert_eq!(header(&whole, "accept-ranges"), Some("bytes"));
    assert_eq!(header(&whole, "x-content-type-options"), Some("nosniff"));
    assert_eq!(header(&whole, "access-control-allow-origin"), None);
    assert_eq!(read_body(whole).await, payload);

    let oob = serve_video(&h.app, &name, Some("bytes=200-")).await;
    assert_eq!(oob.status, 416);
    assert_eq!(header(&oob, "content-range"), Some("bytes */100"));

    assert_eq!(serve_video(&h.app, "unknown.mp4", None).await.status, 404);
    assert_eq!(
        serve_video(&h.app, &format!("{}.mp4", "f".repeat(64)), None)
            .await
            .status,
        404
    );
    assert_eq!(
        serve_video(&h.app, &format!("{}.part", "a".repeat(64)), None)
            .await
            .status,
        404
    );
    assert_eq!(serve_video(&h.app, "../secret.mp4", None).await.status, 400);
}

#[tokio::test]
async fn prefetch_lru_eviction_size_clear_and_restart_sweep() {
    let server = VideoServer::start().await;
    let url1 = server.put("one.mp4", VideoReply::Bytes(vec![1; 1024]));
    let url2 = server.put("two.mp4", VideoReply::Bytes(vec![2; 1024]));
    let url3 = server.put("three.mp4", VideoReply::Bytes(vec![3; 1024]));

    let timing = Timing {
        limit_cap_bytes: Some(2048),
        ..calm()
    };
    let h = Harness::build(&server.base, timing);

    let t1 = track(10, 20_000, vec![vid("clip", url1.clone(), 0, false)]);
    let t2 = track(11, 20_000, vec![vid("loop", url2.clone(), 0, true)]);
    h.player.play(t1.clone(), Some(vec![t1, t2]), None);
    h.player.set_clock(0.0, true);

    wait_now(&h.app, |n| n.src.is_some()).await;
    let cache = h.video.cache();
    let cache_dir = cache.dir().to_path_buf();
    let name1 = file_name(&url1);
    let name2 = file_name(&url2);
    let name3 = file_name(&url3);

    wait_disk(&cache, |dir| {
        dir.join(&name1).is_file() && dir.join(&name2).is_file()
    })
    .await;
    assert_eq!(
        serde_json::from_value::<u64>(
            h.app
                .dispatch("video.cache_size", json!(null))
                .await
                .unwrap()
        )
        .unwrap(),
        2048
    );

    std::fs::write(cache_dir.join("stale.part"), vec![0u8; 500]).unwrap();
    let (app2, _p2, _s2, video2) = h.restart(&server.base, timing);
    assert!(!cache_dir.join("stale.part").exists());
    assert!(cache_dir.join(&name1).is_file());
    let hits_before = server.hits("one.mp4");
    let src: String = serde_json::from_value(
        app2.dispatch("video.fetch", json!({ "url": url1 }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(src, format!("/m/video/{name1}"));
    assert_eq!(server.hits("one.mp4"), hits_before);

    let older = std::time::SystemTime::now() - Duration::from_secs(600);
    let times = std::fs::FileTimes::new()
        .set_accessed(older)
        .set_modified(older);
    std::fs::File::options()
        .write(true)
        .open(cache_dir.join(&name2))
        .unwrap()
        .set_times(times)
        .unwrap();

    let cache2 = video2.cache();
    app2.dispatch("video.fetch", json!({ "url": url3 }))
        .await
        .unwrap();
    wait_disk(&cache2, |dir| {
        dir.join(&name3).is_file() && !dir.join(&name2).is_file()
    })
    .await;
    assert!(cache_dir.join(&name3).is_file());
    assert!(!cache_dir.join(&name2).is_file());
    assert!(video2.cache_size().await.unwrap() <= 2048);

    let cleared: u32 = serde_json::from_value(
        app2.dispatch("video.cache_clear", json!(null))
            .await
            .unwrap(),
    )
    .unwrap();
    assert!(cleared >= 1);
    assert_eq!(video2.cache_size().await.unwrap(), 0);
}

#[tokio::test]
async fn stalled_download_drops_part_and_never_commits_half_written_file() {
    let server = VideoServer::start().await;
    let gate = Gate::closed();
    let stalled_url = server.put(
        "stall.mp4",
        VideoReply::StallBody {
            total: 1000,
            first: vec![5; 20],
            gate: gate.clone(),
        },
    );
    let timing = Timing {
        fetch: FetchTiming {
            headers_timeout: Duration::from_millis(200),
            hedge_after: Duration::from_millis(100),
            chunk_timeout: Duration::from_millis(50),
        },
        ..calm()
    };
    let h = Harness::build(&server.base, timing);

    let src: String = serde_json::from_value(
        h.app
            .dispatch("video.fetch", json!({ "url": stalled_url }))
            .await
            .unwrap(),
    )
    .unwrap();
    let name = src.strip_prefix("/m/video/").unwrap().to_string();
    let cache = h.video.cache();
    let reel = cache.reel(&name).unwrap();
    assert!(cache.ready(&reel, cache.new_reader(), 500).await.is_err());
    assert!(!cache.dir().join(&name).exists());
    assert_eq!(serve_video(&h.app, &name, None).await.status, 404);
    gate.open();
}

#[tokio::test]
async fn gated_headers_stay_loading_until_released_and_enforce_limit_rpc_evicts() {
    let server = VideoServer::start().await;
    let gate = Gate::closed();
    let url = server.put(
        "gated.mp4",
        VideoReply::HoldHeaders {
            data: vec![4; 64],
            gate: gate.clone(),
        },
    );
    let h = Harness::build(&server.base, calm());
    let t = track(20, 60_000, vec![vid("clip", url.clone(), 0, false)]);
    h.player.play(t, None, None);

    let loading = wait_now(&h.app, |n| n.kind == Some(VideoKind::Clip)).await;
    assert_eq!(loading.status, VideoStatus::Loading);
    assert!(loading.src.is_none());

    gate.open();
    let ready = wait_now(&h.app, |n| n.src.is_some()).await;
    assert_eq!(ready.status, VideoStatus::Ready);

    let cache = h.video.cache();
    let active_name = file_name(&url);
    wait_disk(&cache, |dir| dir.join(&active_name).is_file()).await;
    let active = cache.dir().join(&active_name);

    let chunk = 600 * 1024;
    let old = cache.dir().join(format!("{}.mp4", "1".repeat(64)));
    let newer = cache.dir().join(format!("{}.mp4", "2".repeat(64)));
    std::fs::write(&old, vec![0u8; chunk]).unwrap();
    std::fs::write(&newer, vec![0u8; chunk]).unwrap();
    let past = std::time::SystemTime::now() - Duration::from_secs(600);
    let times = std::fs::FileTimes::new()
        .set_accessed(past)
        .set_modified(past);
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_times(times)
        .unwrap();

    let freed: u64 = serde_json::from_value(
        h.app
            .dispatch("video.cache_enforce_limit", json!({ "limit_mb": 1 }))
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(freed, chunk as u64);
    assert!(!old.exists());
    assert!(newer.exists());
    assert!(active.exists());
}
