mod cache_formats;
mod fixtures;
mod rig;
mod server;
mod sources;

use std::sync::Arc;
use std::time::{Duration, Instant};

use sc_cache::Bases;

use crate::fixtures::fixtures;
use crate::rig::{MatrixRig, auth_reply, print_metric, same_bases, track};
use crate::server::{Reply, Server};

async fn run_storage_206_speed(label: &str, id: i64, rate_bps: u64, max_ttfa: Duration) {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let body = payload.clone();
    let storage_path = format!("/soundcloud_tracks_{id}.m4a");
    let expected_path = storage_path.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path == expected_path {
            Reply::range(&body, hit, "audio/mp4").rate_bps(rate_bps)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player
        .play(track(id, fx.m4a_faststart_secs, Some("hq")), None, None);

    let ttfa = rig.wait_playing(id, started, Duration::from_secs(10)).await;
    let (full, cached_path) = rig.wait_cached(id, started, Duration::from_secs(45)).await;

    let ranges = server.range_206_count(&storage_path);
    assert!(
        ranges >= 2,
        "{label}: expected >= 2 HTTP 206 ranges, got {ranges}"
    );
    assert!(
        ttfa < max_ttfa,
        "{label}: TTFA {ttfa:?} exceeded limit {max_ttfa:?}"
    );
    if rate_bps <= 512 * 1024 {
        assert!(
            ttfa * 2 < full,
            "{label}: expected TTFA ({ttfa:?}) < half of full download ({full:?})"
        );
    }
    assert_eq!(rig.now_source().as_deref(), Some("storage"));
    assert_eq!(rig.now_quality().as_deref(), Some("hq"));
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    let speedup = full.as_secs_f64() / ttfa.as_secs_f64().max(0.001);
    print_metric(
        label,
        payload.len(),
        ttfa,
        full,
        &format!(
            "206_reqs={ranges} speedup={speedup:.1}x src=storage ffmpeg={}",
            fx.used_ffmpeg
        ),
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_01_storage_206_fast_10mbps() {
    run_storage_206_speed(
        "01a storage_206 fast 10MB/s",
        101,
        10 * 1024 * 1024,
        Duration::from_secs(2),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_01_storage_206_medium_512kbps() {
    run_storage_206_speed(
        "01b storage_206 med  512KB/s",
        102,
        512 * 1024,
        Duration::from_secs(2),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_01_storage_206_slow_128kbps() {
    run_storage_206_speed(
        "01c storage_206 slow 128KB/s",
        103,
        128 * 1024,
        Duration::from_millis(2500),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_02_storage_206_mid_download_seek_at_128kbps() {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let body = payload.clone();
    let storage_path = "/soundcloud_tracks_104.m4a";
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path == storage_path {
            Reply::range(&body, hit, "audio/mp4").rate_bps(128 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player
        .play(track(104, fx.m4a_faststart_secs, Some("hq")), None, None);

    let ttfa = rig
        .wait_playing(104, started, Duration::from_secs(10))
        .await;
    assert!(
        rig.cache.get_cache_entry("soundcloud:tracks:104").is_none(),
        "track should still be downloading when seeking"
    );

    let target_sec = fx.m4a_faststart_secs * 0.60;
    let seek_started = Instant::now();
    rig.player.seek(target_sec);
    let seek_deadline = Instant::now() + Duration::from_secs(6);
    while rig.engine.position() < target_sec + 0.15 {
        assert!(
            Instant::now() < seek_deadline,
            "seek to {target_sec:.1}s did not advance, pos={:.2}s buffering={} hits={:?}",
            rig.engine.position(),
            rig.engine.is_buffering(),
            server.hits()
        );
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let seek_ms = seek_started.elapsed();
    let pos_after = rig.engine.position();
    tokio::time::sleep(Duration::from_millis(250)).await;
    let pos_advanced = rig.engine.position();
    assert!(
        pos_advanced > pos_after + 0.1,
        "position did not advance after mid-download seek: {pos_after:.2} -> {pos_advanced:.2}"
    );

    let (full, cached_path) = rig.wait_cached(104, started, Duration::from_secs(45)).await;
    let starts = server.range_starts(storage_path);
    let jumped = starts.iter().any(|&off| off > (payload.len() as u64) / 3);
    assert!(
        jumped,
        "expected 206 jump into upper half, starts={starts:?}"
    );
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "02  storage_206 mid-dl seek 60%",
        payload.len(),
        ttfa,
        full,
        &format!(
            "seek={}ms pos={pos_after:.1}s->{pos_advanced:.1}s ranges={}",
            seek_ms.as_millis(),
            starts.len()
        ),
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_03_storage_200_fallback_ignores_range() {
    let fx = fixtures();
    let payload = Arc::new(fx.mp3_128k.clone());
    let body = payload.clone();
    let storage_path = "/soundcloud_tracks_105.m4a";
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path == storage_path {
            Reply::full_no_range((*body).clone(), "audio/mpeg").rate_bps(192 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player
        .play(track(105, fx.mp3_secs, Some("hq")), None, None);

    let ttfa = rig
        .wait_playing(105, started, Duration::from_secs(10))
        .await;
    assert!(
        rig.cache.get_cache_entry("soundcloud:tracks:105").is_none(),
        "expected progressive playback before 200 EOF"
    );
    let (full, cached_path) = rig.wait_cached(105, started, Duration::from_secs(30)).await;
    assert!(
        ttfa * 2 < full,
        "TTFA {ttfa:?} was not ahead of EOF {full:?}"
    );
    assert_eq!(server.range_206_count(storage_path), 0);
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "03  storage_200 no-range fallback",
        payload.len(),
        ttfa,
        full,
        "status=200 progressive=yes",
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_04_storage_206_disconnect_hop_failover() {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let storage_path = "/soundcloud_tracks_106.m4a";

    let body_drop = payload.clone();
    let drop_server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        if path == storage_path {
            Reply::range(&body_drop, hit, "audio/mp4")
                .rate_bps(512 * 1024)
                .cut_after(128 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let body_ok = payload.clone();
    let ok_server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path == storage_path {
            Reply::range(&body_ok, hit, "audio/mp4").rate_bps(1024 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let bases = Bases {
        api: ok_server.base.clone(),
        api_star: ok_server.base.clone(),
        stream: ok_server.base.clone(),
        stream_star: ok_server.base.clone(),
        storage: ok_server.base.clone(),
        storage_star: drop_server.base.clone(),
    };
    let rig = MatrixRig::start(bases, None, true).await;
    let started = Instant::now();
    rig.player
        .play(track(106, fx.m4a_faststart_secs, Some("hq")), None, None);

    let ttfa = rig
        .wait_playing(106, started, Duration::from_secs(10))
        .await;
    let (full, cached_path) = rig.wait_cached(106, started, Duration::from_secs(30)).await;

    assert!(rig.engine.is_playing(), "playback died during hop failover");
    let drop_hits = drop_server.range_206_count(storage_path);
    let ok_starts = ok_server.range_starts(storage_path);
    assert!(drop_hits >= 1, "drop server was not hit");
    assert!(
        ok_starts.contains(&(128 * 1024)),
        "expected failover resume at 131072, got {ok_starts:?}"
    );
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "04  storage_206 hop failover",
        payload.len(),
        ttfa,
        full,
        &format!("cut_at=128KiB backup_206={}", ok_starts.len()),
    );
    rig.engine.stop();
}
