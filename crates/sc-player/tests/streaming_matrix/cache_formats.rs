use std::sync::Arc;
use std::time::{Duration, Instant};

use sc_cache::{Ask, Priority};

use crate::fixtures::fixtures;
use crate::rig::{MatrixRig, print_metric, same_bases, track, urn};
use crate::server::{Reply, Server};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_10_local_cache_hit_instant_zero_http() {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let body = payload.clone();
    let server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        if path == "/soundcloud_tracks_112.m4a" {
            Reply::range(&body, hit, "audio/mp4")
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let ask = Ask {
        duration_ms: Some((fx.m4a_faststart_secs * 1000.0) as u64),
        storage_quality: Some(sc_cache::PlaybackQuality::Hq),
        quality: Some(sc_cache::PlaybackQuality::Hq),
    };
    rig.cache
        .ensure(&urn(112), &ask, Priority::Playback)
        .await
        .unwrap();

    let warm = Instant::now();
    rig.player
        .play(track(112, fx.m4a_faststart_secs, Some("hq")), None, None);
    let _warm_ttfa = rig.wait_playing(112, warm, Duration::from_secs(5)).await;
    rig.engine.stop();
    rig.player.set_queue(Vec::new());
    tokio::time::sleep(Duration::from_millis(50)).await;

    let is_audio_hit = |path: &str| {
        path.starts_with("/soundcloud_tracks_")
            || path.starts_with("/download/")
            || path.contains("/stream")
    };
    let audio_hits_before = server
        .hits()
        .iter()
        .filter(|rec| is_audio_hit(&rec.hit.path))
        .count();

    let started = Instant::now();
    rig.player
        .play(track(112, fx.m4a_faststart_secs, Some("hq")), None, None);
    let ttfa = rig.wait_playing(112, started, Duration::from_secs(5)).await;
    let audio_hits_after = server
        .hits()
        .iter()
        .filter(|rec| is_audio_hit(&rec.hit.path))
        .count();

    assert_eq!(
        audio_hits_after,
        audio_hits_before,
        "expected zero audio HTTP requests on cache hit, hits={:?}",
        server.hits()
    );
    assert!(
        ttfa < Duration::from_millis(250),
        "cache hit TTFA too slow: {ttfa:?}"
    );

    print_metric(
        "10  local cache hit",
        payload.len(),
        ttfa,
        ttfa,
        "http_reqs=0 hit=true",
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_11_fast_track_skip_aborts_slow_orphan_part() {
    let fx = fixtures();
    let track_a = Arc::new(fx.m4a_faststart.clone());
    let track_b = Arc::new(fx.mp3_128k.clone());
    let a_body = track_a.clone();
    let b_body = track_b.clone();
    let server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        if path == "/soundcloud_tracks_113.m4a" {
            Reply::range(&a_body, hit, "audio/mp4").rate_bps(64 * 1024)
        } else if path == "/soundcloud_tracks_114.m4a" {
            Reply::range(&b_body, hit, "audio/mpeg").rate_bps(10 * 1024 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let ta = track(113, fx.m4a_faststart_secs, Some("hq"));
    let tb = track(114, fx.mp3_secs, Some("hq"));
    let started_a = Instant::now();
    rig.player.play(ta.clone(), Some(vec![ta, tb]), None);
    let _ttfa_a = rig
        .wait_playing(113, started_a, Duration::from_secs(10))
        .await;
    tokio::time::sleep(Duration::from_millis(200)).await;

    let skip_started = Instant::now();
    rig.player.next();
    let ttfa_b = rig
        .wait_playing(114, skip_started, Duration::from_secs(5))
        .await;
    let (full_b, _) = rig
        .wait_cached(114, skip_started, Duration::from_secs(10))
        .await;

    let clean_deadline = Instant::now() + Duration::from_secs(5);
    while rig
        .part_files()
        .iter()
        .any(|name| name.contains("soundcloud_tracks_113"))
        && Instant::now() < clean_deadline
    {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        !rig.part_files()
            .iter()
            .any(|name| name.contains("soundcloud_tracks_113")),
        "orphan .part files for skipped track A left behind: {:?} progress={:?} hits={:?}",
        rig.part_files(),
        rig.slice(&format!("{}{}", sc_cache::DOWNLOAD_PREFIX, urn(113))),
        server.hits()
    );
    assert!(
        rig.cache.get_cache_entry(&urn(113)).is_none(),
        "skipped slow track A should have been aborted, not cached"
    );

    rig.engine.stop();
    let stop_deadline = Instant::now() + Duration::from_secs(5);
    while !rig.part_files().is_empty() && Instant::now() < stop_deadline {
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        rig.part_files().is_empty(),
        "orphan .part files left after stop: {:?}",
        rig.part_files()
    );

    print_metric(
        "11  fast skip aborts slow .part",
        track_b.len(),
        ttfa_b,
        full_b,
        "orphan_parts=0 track_a_cached=false",
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_12_formats_opus_and_moov_at_end_via_206() {
    let fx = fixtures();
    let opus = Arc::new(fx.ogg_opus.clone());
    let moov_end = Arc::new(fx.m4a_moov_end.clone());
    let opus_srv = opus.clone();
    let moov_srv = moov_end.clone();
    let server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        if path == "/soundcloud_tracks_115.m4a" {
            Reply::range(&opus_srv, hit, "audio/ogg").rate_bps(256 * 1024)
        } else if path == "/soundcloud_tracks_116.m4a" {
            Reply::range(&moov_srv, hit, "audio/mp4").rate_bps(512 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;

    let s1 = Instant::now();
    rig.player
        .play(track(115, fx.opus_secs, Some("hq")), None, None);
    let ttfa_opus = rig.wait_playing(115, s1, Duration::from_secs(10)).await;
    let (full_opus, p1) = rig.wait_cached(115, s1, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(&p1).unwrap(), *opus);
    print_metric(
        "12a format Ogg Opus 206 256KB/s",
        opus.len(),
        ttfa_opus,
        full_opus,
        &format!(
            "206_reqs={}",
            server.range_206_count("/soundcloud_tracks_115.m4a")
        ),
    );

    let s2 = Instant::now();
    rig.player
        .play(track(116, fx.m4a_moov_end_secs, Some("hq")), None, None);
    let ttfa_moov = rig.wait_playing(116, s2, Duration::from_secs(10)).await;
    let (full_moov, p2) = rig.wait_cached(116, s2, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(&p2).unwrap(), *moov_end);
    print_metric(
        "12b format M4A moov-end 206 512KB/s",
        moov_end.len(),
        ttfa_moov,
        full_moov,
        &format!(
            "206_reqs={}",
            server.range_206_count("/soundcloud_tracks_116.m4a")
        ),
    );
    rig.engine.stop();
}
