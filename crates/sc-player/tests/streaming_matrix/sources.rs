use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::watch;

use crate::fixtures::{XorDecryptor, base64_encode, fixtures, xor_encrypt};
use crate::rig::{MatrixRig, auth_reply, print_metric, same_bases, track, urn};
use crate::server::{Reply, Server};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_05_api_stream_307_to_206_hq() {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let body = payload.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            Reply::redirect("/proxy-206/107")
        } else if path == "/proxy-206/107" {
            Reply::range(&body, hit, "audio/mp4")
                .header("x-audio-quality", "hq")
                .rate_bps(256 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player
        .play(track(107, fx.m4a_faststart_secs, None), None, None);

    let ttfa = rig
        .wait_playing(107, started, Duration::from_secs(10))
        .await;
    let (full, cached_path) = rig.wait_cached(107, started, Duration::from_secs(30)).await;

    let ranges = server.range_206_count("/proxy-206/107");
    assert!(ranges >= 2, "expected >= 2 HTTP 206 ranges, got {ranges}");
    assert!(ttfa * 2 < full, "TTFA {ttfa:?} not ahead of full {full:?}");
    assert_eq!(rig.now_quality().as_deref(), Some("hq"));
    assert_eq!(rig.now_source().as_deref(), Some("api"));
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "05  api /stream 307->206 HQ",
        payload.len(),
        ttfa,
        full,
        &format!("206_reqs={ranges} quality=hq src=api"),
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_06_api_stream_200_chunked_no_content_length() {
    let fx = fixtures();
    let payload = Arc::new(fx.mp3_128k.clone());
    let body = payload.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path.starts_with("/tracks/") && path.ends_with("/stream") {
            Reply::redirect("/chunked/108")
        } else if path == "/chunked/108" {
            Reply::chunked_stream((*body).clone(), "audio/mpeg")
                .header("x-audio-quality", "hq")
                .rate_bps(192 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player.play(track(108, fx.mp3_secs, None), None, None);

    let ttfa = rig
        .wait_playing(108, started, Duration::from_secs(10))
        .await;
    assert!(
        rig.cache.get_cache_entry(&urn(108)).is_none(),
        "expected playback before chunked upstream EOF"
    );
    let (full, cached_path) = rig.wait_cached(108, started, Duration::from_secs(30)).await;
    assert!(ttfa * 2 < full, "TTFA {ttfa:?} not ahead of EOF {full:?}");
    assert_eq!(rig.now_source().as_deref(), Some("api"));
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "06  api /stream 200 chunked",
        payload.len(),
        ttfa,
        full,
        "chunked=yes content_len=none src=api",
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_07_direct_progressive_206_with_seek() {
    let fx = fixtures();
    let payload = Arc::new(fx.m4a_faststart.clone());
    let body = payload.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path.starts_with("/download/") {
            let json = format!(
                r#"{{"candidates":[{{"kind":"progressive","quality":"hq","preset":"aac_160k","url":"http://{}/direct/109.m4a"}}]}}"#,
                hit.host
            );
            Reply::json(200, &json)
        } else if path == "/direct/109.m4a" {
            Reply::range(&body, hit, "audio/mp4").rate_bps(256 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player
        .play(track(109, fx.m4a_faststart_secs, None), None, None);

    let ttfa = rig
        .wait_playing(109, started, Duration::from_secs(10))
        .await;
    assert_eq!(rig.now_source().as_deref(), Some("direct"));

    let target = fx.m4a_faststart_secs * 0.55;
    let seek_at = Instant::now();
    rig.player.seek(target);
    let seek_deadline = Instant::now() + Duration::from_secs(5);
    while rig.engine.position() < target - 2.0 {
        assert!(Instant::now() < seek_deadline, "direct 206 seek timed out");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let seek_ms = seek_at.elapsed();
    let (full, cached_path) = rig.wait_cached(109, started, Duration::from_secs(30)).await;
    let ranges = server.range_206_count("/direct/109.m4a");
    assert!(ranges >= 2);
    assert_eq!(std::fs::read(&cached_path).unwrap(), *payload);

    print_metric(
        "07  direct progressive 206 256KB/s",
        payload.len(),
        ttfa,
        full,
        &format!(
            "seek={}ms 206_reqs={ranges} src=direct",
            seek_ms.as_millis()
        ),
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_08_direct_hls_fmp4_starts_before_remaining_segments() {
    let fx = fixtures();
    let (gate_tx, gate_rx) = watch::channel(false);
    let init = Arc::new(fx.hls_init.clone());
    let segs = Arc::new(fx.hls_segments.clone());
    let mut expected = fx.hls_init.clone();
    for seg in &fx.hls_segments {
        expected.extend_from_slice(seg);
    }
    let seg_count = segs.len();
    let init_srv = init.clone();
    let segs_srv = segs.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path.starts_with("/download/") {
            let json = format!(
                r#"{{"candidates":[{{"kind":"hls","quality":"hq","preset":"aac_160k","manifest_url":"http://{}/hls/index.m3u8"}}]}}"#,
                hit.host
            );
            Reply::json(200, &json)
        } else if path == "/hls/index.m3u8" {
            let mut m3u8 = String::from("#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n");
            for idx in 0..seg_count {
                m3u8.push_str(&format!("#EXTINF:5.0,\nseg{idx}.m4s\n"));
            }
            m3u8.push_str("#EXT-X-ENDLIST\n");
            Reply::full_no_range(m3u8.into_bytes(), "application/vnd.apple.mpegurl")
        } else if path == "/hls/init.mp4" {
            Reply::full_no_range((*init_srv).clone(), "video/mp4")
        } else if let Some(idx) = path
            .strip_prefix("/hls/seg")
            .and_then(|s| s.strip_suffix(".m4s"))
            .and_then(|n| n.parse::<usize>().ok())
        {
            let reply = Reply::full_no_range(segs_srv[idx].clone(), "video/iso.segment");
            if idx == 0 {
                reply
            } else {
                reply.wait_on(gate_rx.clone())
            }
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(same_bases(&server.base), None, false).await;
    let started = Instant::now();
    rig.player.play(track(110, fx.hls_secs, None), None, None);

    let ttfa = rig
        .wait_playing(110, started, Duration::from_secs(10))
        .await;
    assert!(
        rig.cache.get_cache_entry(&urn(110)).is_none(),
        "HLS should start playing while segments 1..N are still gated"
    );
    assert_eq!(rig.now_source().as_deref(), Some("direct"));
    let _ = gate_tx.send(true);

    let (full, cached_path) = rig.wait_cached(110, started, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(&cached_path).unwrap(), expected);

    print_metric(
        "08  direct HLS fMP4 gated segs",
        expected.len(),
        ttfa,
        full,
        &format!("segs={seg_count} started_on_seg0=yes src=direct"),
    );
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn case_09_direct_encrypted_hls_starts_on_first_segment() {
    let fx = fixtures();
    let key = [0x5Au8; 16];
    let init_b64 = base64_encode(&fx.hls_init);
    let key_b64 = base64_encode(&key);
    let mut expected = fx.hls_init.clone();
    for seg in &fx.hls_segments {
        expected.extend_from_slice(seg);
    }
    let enc_segs: Arc<Vec<Vec<u8>>> = Arc::new(
        fx.hls_segments
            .iter()
            .map(|seg| xor_encrypt(seg, &key))
            .collect(),
    );
    let seg_count = enc_segs.len();
    let (gate_tx, gate_rx) = watch::channel(false);
    let enc_srv = enc_segs.clone();
    let server = Server::start(move |hit| {
        if let Some(reply) = auth_reply(hit) {
            return reply;
        }
        let path = hit.path.split('?').next().unwrap_or("");
        if path.starts_with("/download/") {
            let urls: Vec<String> = (0..seg_count)
                .map(|idx| format!(r#""http://{}/enc/seg{idx}.m4s""#, hit.host))
                .collect();
            let json = format!(
                r#"{{"candidates":[{{"kind":"encrypted-hls","quality":"hq","preset":"aac_160k","init_base64":"{init_b64}","segments":[{}],"key_base64":"{key_b64}"}}]}}"#,
                urls.join(",")
            );
            Reply::json(200, &json)
        } else if let Some(idx) = path
            .strip_prefix("/enc/seg")
            .and_then(|s| s.strip_suffix(".m4s"))
            .and_then(|n| n.parse::<usize>().ok())
        {
            let reply = Reply::full_no_range(enc_srv[idx].clone(), "application/octet-stream");
            if idx == 0 {
                reply
            } else {
                reply.wait_on(gate_rx.clone())
            }
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = MatrixRig::start(
        same_bases(&server.base),
        Some(Arc::new(XorDecryptor)),
        false,
    )
    .await;
    let started = Instant::now();
    rig.player.play(track(111, fx.hls_secs, None), None, None);

    let ttfa = rig
        .wait_playing(111, started, Duration::from_secs(10))
        .await;
    assert!(
        rig.cache.get_cache_entry(&urn(111)).is_none(),
        "encrypted HLS should start playing before segments 1..N arrive"
    );
    assert_eq!(rig.now_source().as_deref(), Some("direct"));
    let _ = gate_tx.send(true);

    let (full, cached_path) = rig.wait_cached(111, started, Duration::from_secs(20)).await;
    assert_eq!(std::fs::read(&cached_path).unwrap(), expected);

    print_metric(
        "09  direct encrypted HLS gated",
        expected.len(),
        ttfa,
        full,
        &format!("segs={seg_count} decrypted_on_seg0=yes src=direct"),
    );
    rig.engine.stop();
}
