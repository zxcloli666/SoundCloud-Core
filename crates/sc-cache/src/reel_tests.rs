use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use base64::Engine as _;
use tokio::sync::watch;

use crate::meta::{DownloadSource, PlaybackQuality};
use crate::ports::Decryptor;
use crate::reel::{AudioStream, PlaybackSource};
use crate::request::{Priority, Request};
use crate::testing::{Hit, Reply, Server, fixture, fixture_full, server_bases};

const URN: &str = "soundcloud:tracks:777";
const TWO_MB: usize = 2 * 1024 * 1024;

fn m4a_payload(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00M4A isomiso2");
    while out.len() < len {
        let idx = out.len();
        out.push(((idx.wrapping_mul(31) ^ (idx >> 8)) & 0xff) as u8);
    }
    out.truncate(len);
    out
}

fn mp3_payload(len: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    out.extend_from_slice(b"ID3\x04\x00\x00\x00\x00\x00\x00");
    while out.len() < len {
        let idx = out.len();
        out.push(((idx.wrapping_mul(17) ^ (idx >> 7)) & 0xff) as u8);
    }
    out.truncate(len);
    out
}

fn range_span(hit: &Hit) -> Option<(u64, Option<u64>)> {
    let value = hit
        .headers
        .iter()
        .find(|(name, _)| name == "range")
        .map(|(_, value)| value.as_str())?;
    let span = value.strip_prefix("bytes=")?;
    let (start, end) = span.split_once('-')?;
    let start: u64 = start.parse().ok()?;
    let end = if end.is_empty() {
        None
    } else {
        Some(end.parse().ok()?)
    };
    Some((start, end))
}

async fn read_at_blocking(stream: Arc<AudioStream>, offset: u64, len: usize) -> Vec<u8> {
    tokio::task::spawn_blocking(move || {
        let cancel = AtomicBool::new(false);
        let mut out = vec![0u8; len];
        let mut filled = 0;
        while filled < len {
            let n = stream
                .read_at(offset + filled as u64, &mut out[filled..], &cancel)
                .unwrap();
            if n == 0 {
                break;
            }
            filled += n;
        }
        out.truncate(filled);
        out
    })
    .await
    .unwrap()
}

fn storage_request(urls: Vec<String>) -> Request {
    Request {
        urn: URN.to_string(),
        urls: Vec::new(),
        download_urls: Vec::new(),
        storage_urls: urls,
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Hq,
        liked: false,
        expected_duration_ms: Some(180_000),
        priority: Priority::Playback,
    }
}

struct XorDecryptor;

impl Decryptor for XorDecryptor {
    fn decrypt_segment(&self, segment: &[u8], key: &[u8; 16]) -> Result<Vec<u8>, String> {
        Ok(segment
            .iter()
            .enumerate()
            .map(|(i, byte)| byte ^ key[i % key.len()])
            .collect())
    }
}

#[tokio::test]
async fn storage_206_opens_live_immediately_scales_window_and_commits() {
    let payload = Arc::new(m4a_payload(TWO_MB));
    let body = payload.clone();
    let server =
        Server::start(move |hit| Reply::range((*body).clone(), hit).rate_bps(256 * 1024)).await;
    let rig = fixture("reel-storage-206");

    let started = Instant::now();
    let source = rig
        .cache
        .open_playback_request(storage_request(vec![server.url("/track.m4a")]))
        .await
        .unwrap();
    let open_elapsed = started.elapsed();

    let PlaybackSource::Live(stream) = source else {
        panic!("expected live playback source");
    };
    let stream = Arc::new(stream);
    assert!(
        open_elapsed < Duration::from_millis(500),
        "opened too slowly: {open_elapsed:?}"
    );
    assert!(stream.supports_range());
    assert_eq!(stream.total_len(), Some(TWO_MB as u64));
    assert_eq!(stream.source(), DownloadSource::Storage);
    assert_eq!(stream.quality(), PlaybackQuality::Hq);

    let head = read_at_blocking(stream.clone(), 0, 4096).await;
    assert_eq!(head, &payload[..4096]);

    let committed = stream.on_complete().await.unwrap();
    assert!(committed.starts_with(&rig.cache.roots.incoming));
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);
    assert!(stream.range_requests() >= 2);
    assert!(stream.last_speed_bps() > 64 * 1024);

    let spans: Vec<(u64, u64)> = server
        .hits()
        .iter()
        .filter_map(range_span)
        .filter_map(|(start, end)| end.map(|end| (start, end - start + 1)))
        .collect();
    assert!(spans.len() >= 2, "spans={spans:?}");
    assert_eq!(spans[0], (0, 256 * 1024));
    assert!(
        spans[1].1 > 256 * 1024,
        "adaptive window did not grow: {spans:?}"
    );
}

#[tokio::test]
async fn storage_206_mid_download_seek_preempts_and_fills_gap() {
    let payload = Arc::new(m4a_payload(TWO_MB));
    let body = payload.clone();
    let server = Server::start(move |hit| {
        let rate = match range_span(hit) {
            Some((0, _)) => 128 * 1024,
            _ => 4 * 1024 * 1024,
        };
        Reply::range((*body).clone(), hit).rate_bps(rate)
    })
    .await;
    let rig = fixture("reel-seek");

    let PlaybackSource::Live(stream) = rig
        .cache
        .open_playback_request(storage_request(vec![server.url("/track.m4a")]))
        .await
        .unwrap()
    else {
        panic!("expected live playback source");
    };
    let stream = Arc::new(stream);
    assert!(stream.bytes_downloaded() < (TWO_MB as u64) / 2);

    let seek_offset = 1_500_000u64;
    let seek_started = Instant::now();
    let sought = read_at_blocking(stream.clone(), seek_offset, 8192).await;
    let seek_elapsed = seek_started.elapsed();

    assert!(
        seek_elapsed < Duration::from_millis(500),
        "seek too slow: {seek_elapsed:?}"
    );
    assert_eq!(
        sought,
        &payload[seek_offset as usize..seek_offset as usize + 8192]
    );
    assert!(
        server
            .hits()
            .iter()
            .filter_map(range_span)
            .any(|(start, _)| start == seek_offset),
        "expected range request at {seek_offset}, hits={:?}",
        server.hits()
    );

    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);
}

#[tokio::test]
async fn storage_200_fallback_opens_live_and_commits() {
    let payload = Arc::new(mp3_payload(512 * 1024));
    let body = payload.clone();
    let server = Server::start(move |_| Reply::body((*body).clone()).rate_bps(256 * 1024)).await;
    let rig = fixture("reel-200");

    let started = Instant::now();
    let PlaybackSource::Live(stream) = rig
        .cache
        .open_playback_request(storage_request(vec![server.url("/track.mp3")]))
        .await
        .unwrap()
    else {
        panic!("expected live playback source");
    };
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(!stream.supports_range());
    assert_eq!(stream.total_len(), Some(payload.len() as u64));

    let stream = Arc::new(stream);
    let head = read_at_blocking(stream.clone(), 0, 4096).await;
    assert_eq!(head, &payload[..4096]);

    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);
}

#[tokio::test]
async fn storage_disconnect_fails_over_to_next_hop_without_losing_bytes() {
    let payload = Arc::new(m4a_payload(512 * 1024));
    let cut_body = payload.clone();
    let broken =
        Server::start(move |hit| Reply::range((*cut_body).clone(), hit).cut_after(128 * 1024))
            .await;
    let healthy_body = payload.clone();
    let healthy = Server::start(move |hit| Reply::range((*healthy_body).clone(), hit)).await;
    let rig = fixture("reel-failover");

    let PlaybackSource::Live(stream) = rig
        .cache
        .open_playback_request(storage_request(vec![
            broken.url("/track.m4a"),
            healthy.url("/track.m4a"),
        ]))
        .await
        .unwrap()
    else {
        panic!("expected live playback source");
    };
    let stream = Arc::new(stream);
    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);

    let healthy_starts: Vec<u64> = healthy
        .hits()
        .iter()
        .filter_map(range_span)
        .map(|(start, _)| start)
        .collect();
    assert!(
        healthy_starts.contains(&(128 * 1024)),
        "expected resume at 131072, got {healthy_starts:?}"
    );
}

#[tokio::test]
async fn api_stream_supports_206_with_quality_and_200_chunked_without_length() {
    let payload = Arc::new(mp3_payload(400 * 1024));
    let body_206 = payload.clone();
    let server_206 = Server::start(move |hit| {
        if hit.path.starts_with("/tracks/") {
            Reply::redirect("/stream-206")
        } else if hit.path == "/stream-206" {
            Reply::range((*body_206).clone(), hit)
                .header("x-audio-quality", "hq")
                .rate_bps(512 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;
    let rig = fixture("reel-api-206");
    let req = Request {
        urn: URN.to_string(),
        urls: vec![server_206.url("/tracks/soundcloud%3Atracks%3A777/stream?hq=true&quality=hq")],
        download_urls: Vec::new(),
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };
    let PlaybackSource::Live(stream) = rig.cache.open_playback_request(req).await.unwrap() else {
        panic!("expected live stream");
    };
    assert_eq!(stream.source(), DownloadSource::Api);
    assert_eq!(stream.quality(), PlaybackQuality::Hq);
    assert!(stream.supports_range());
    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);

    let body_chunked = payload.clone();
    let server_chunked = Server::start(move |hit| {
        if hit.path.starts_with("/tracks/") {
            Reply::redirect("/stream-chunked")
        } else if hit.path == "/stream-chunked" {
            Reply::body((*body_chunked).clone())
                .chunked()
                .header("x-audio-quality", "hq")
                .rate_bps(512 * 1024)
        } else {
            Reply::status(404)
        }
    })
    .await;
    let rig2 = fixture("reel-api-chunked");
    let req2 = Request {
        urn: URN.to_string(),
        urls: vec![
            server_chunked.url("/tracks/soundcloud%3Atracks%3A777/stream?hq=true&quality=hq"),
        ],
        download_urls: Vec::new(),
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };
    let started = Instant::now();
    let PlaybackSource::Live(stream2) = rig2.cache.open_playback_request(req2).await.unwrap()
    else {
        panic!("expected live chunked stream");
    };
    assert!(started.elapsed() < Duration::from_millis(500));
    assert!(!stream2.supports_range());
    assert_eq!(stream2.total_len(), None);
    let committed2 = stream2.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed2).unwrap(), *payload);
}

#[tokio::test]
async fn direct_progressive_206_hls_and_encrypted_hls_stream_progressively() {
    let prog_payload = Arc::new(mp3_payload(350 * 1024));
    let prog_body = prog_payload.clone();
    let prog_server = Server::start(move |hit| {
        if hit.path.starts_with("/download/") {
            let host = hit
                .headers
                .iter()
                .find(|(name, _)| name == "host")
                .map(|(_, value)| value.as_str())
                .unwrap();
            let json = format!(
                r#"{{"candidates":[{{"kind":"progressive","quality":"hq","preset":"aac_160k","url":"http://{host}/prog.mp3"}}]}}"#
            );
            Reply::json(200, &json)
        } else if hit.path == "/prog.mp3" {
            Reply::range((*prog_body).clone(), hit)
        } else {
            Reply::status(404)
        }
    })
    .await;
    let rig_prog = fixture("reel-direct-prog");
    let req_prog = Request {
        urn: URN.to_string(),
        urls: Vec::new(),
        download_urls: vec![prog_server.url("/download/soundcloud%3Atracks%3A777")],
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };
    let PlaybackSource::Live(prog_stream) = rig_prog
        .cache
        .open_playback_request(req_prog)
        .await
        .unwrap()
    else {
        panic!("expected live progressive stream");
    };
    assert_eq!(prog_stream.source(), DownloadSource::Direct);
    assert!(prog_stream.supports_range());
    let prog_path = prog_stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&prog_path).unwrap(), *prog_payload);

    let (gate_tx, gate_rx) = watch::channel(false);
    let init_bytes = b"\x00\x00\x00\x20ftypM4A \x00\x00\x00\x00M4A isomiso2".to_vec();
    let segs: Vec<Vec<u8>> = (0..6).map(|i| vec![(i + 1) as u8; 8 * 1024]).collect();
    let mut expected_hls = init_bytes.clone();
    for seg in &segs {
        expected_hls.extend_from_slice(seg);
    }
    let hls_init = Arc::new(init_bytes.clone());
    let hls_segs = Arc::new(segs.clone());
    let hls_server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or_default();
        if path.starts_with("/download/") {
            let host = hit
                .headers
                .iter()
                .find(|(name, _)| name == "host")
                .map(|(_, value)| value.as_str())
                .unwrap();
            let json = format!(
                r#"{{"candidates":[{{"kind":"hls","quality":"hq","preset":"aac_160k","manifest_url":"http://{host}/index.m3u8"}}]}}"#
            );
            Reply::json(200, &json)
        } else if path == "/index.m3u8" {
            let body = "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\nseg0.m4s\nseg1.m4s\nseg2.m4s\nseg3.m4s\nseg4.m4s\nseg5.m4s\n#EXT-X-ENDLIST\n";
            Reply::body(body.as_bytes().to_vec())
        } else if path == "/init.mp4" {
            Reply::body((*hls_init).clone())
        } else if let Some(idx) = path
            .strip_prefix("/seg")
            .and_then(|rest| rest.strip_suffix(".m4s"))
            .and_then(|num| num.parse::<usize>().ok())
        {
            let reply = Reply::body(hls_segs[idx].clone());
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
    let rig_hls = fixture("reel-direct-hls");
    let req_hls = Request {
        urn: URN.to_string(),
        urls: Vec::new(),
        download_urls: vec![hls_server.url("/download/soundcloud%3Atracks%3A777")],
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };
    let PlaybackSource::Live(hls_stream) =
        rig_hls.cache.open_playback_request(req_hls).await.unwrap()
    else {
        panic!("expected live HLS stream");
    };
    let hls_stream = Arc::new(hls_stream);
    let first_chunk =
        read_at_blocking(hls_stream.clone(), 0, init_bytes.len() + segs[0].len()).await;
    assert_eq!(
        first_chunk,
        &expected_hls[..init_bytes.len() + segs[0].len()]
    );
    assert!(!hls_stream.is_complete());
    let _ = gate_tx.send(true);
    let hls_path = hls_stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&hls_path).unwrap(), expected_hls);

    let key = [0x5Au8; 16];
    let b64 = base64::engine::general_purpose::STANDARD;
    let init_b64 = b64.encode(&init_bytes);
    let key_b64 = b64.encode(key);
    let enc_segs: Arc<Vec<Vec<u8>>> = Arc::new(
        segs.iter()
            .map(|plain| {
                plain
                    .iter()
                    .enumerate()
                    .map(|(i, byte)| byte ^ key[i % key.len()])
                    .collect()
            })
            .collect(),
    );
    let (enc_tx, enc_rx) = watch::channel(false);
    let enc_segs_srv = enc_segs.clone();
    let enc_server = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or_default();
        if path.starts_with("/download/") {
            let host = hit
                .headers
                .iter()
                .find(|(name, _)| name == "host")
                .map(|(_, value)| value.as_str())
                .unwrap();
            let seg_urls: Vec<String> = (0..6)
                .map(|i| format!(r#""http://{host}/enc{i}.m4s""#))
                .collect();
            let json = format!(
                r#"{{"candidates":[{{"kind":"encrypted-hls","quality":"hq","preset":"aac_160k","init_base64":"{init_b64}","segments":[{}],"key_base64":"{key_b64}"}}]}}"#,
                seg_urls.join(",")
            );
            Reply::json(200, &json)
        } else if let Some(idx) = path
            .strip_prefix("/enc")
            .and_then(|rest| rest.strip_suffix(".m4s"))
            .and_then(|num| num.parse::<usize>().ok())
        {
            let reply = Reply::body(enc_segs_srv[idx].clone());
            if idx == 0 {
                reply
            } else {
                reply.wait_on(enc_rx.clone())
            }
        } else {
            Reply::status(404)
        }
    })
    .await;
    let rig_enc = fixture_full(
        "reel-direct-enc-hls",
        server_bases(&enc_server),
        None,
        Some(Arc::new(XorDecryptor)),
    );
    let req_enc = Request {
        urn: URN.to_string(),
        urls: Vec::new(),
        download_urls: vec![enc_server.url("/download/soundcloud%3Atracks%3A777")],
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };
    let PlaybackSource::Live(enc_stream) =
        rig_enc.cache.open_playback_request(req_enc).await.unwrap()
    else {
        panic!("expected live encrypted HLS stream");
    };
    let enc_stream = Arc::new(enc_stream);
    let first_dec = read_at_blocking(enc_stream.clone(), 0, init_bytes.len() + segs[0].len()).await;
    assert_eq!(first_dec, &expected_hls[..init_bytes.len() + segs[0].len()]);
    assert!(!enc_stream.is_complete());
    let _ = enc_tx.send(true);
    let enc_path = enc_stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&enc_path).unwrap(), expected_hls);
}

#[tokio::test]
async fn dropping_stream_below_half_aborts_and_removes_part_file() {
    let payload = Arc::new(m4a_payload(TWO_MB));
    let body = payload.clone();
    let server =
        Server::start(move |hit| Reply::range((*body).clone(), hit).rate_bps(128 * 1024)).await;
    let rig = fixture("reel-abort");

    let PlaybackSource::Live(stream) = rig
        .cache
        .open_playback_request(storage_request(vec![server.url("/track.m4a")]))
        .await
        .unwrap()
    else {
        panic!("expected live playback source");
    };
    assert!(stream.bytes_downloaded() < (TWO_MB as u64) / 2);
    drop(stream);

    for _ in 0..80 {
        let entries: Vec<_> = std::fs::read_dir(&rig.cache.roots.incoming)
            .unwrap()
            .filter_map(Result::ok)
            .collect();
        if entries.is_empty() && rig.cache.downloads.get(URN).is_none() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    let left: Vec<_> = std::fs::read_dir(&rig.cache.roots.incoming)
        .unwrap()
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    panic!("orphan files or progress left behind: {left:?}");
}

#[tokio::test]
async fn invalid_audio_html_is_rejected_before_open_and_falls_back_to_next_source() {
    let html = Arc::new(b"<html><body>502 Bad Gateway</body></html>".repeat(512));
    let html_body = html.clone();
    let bad_storage = Server::start(move |hit| Reply::range((*html_body).clone(), hit)).await;

    let valid = Arc::new(mp3_payload(128 * 1024));
    let valid_body = valid.clone();
    let good_api = Server::start(move |hit| {
        if hit.path.starts_with("/tracks/") {
            Reply::redirect("/ok.mp3")
        } else if hit.path == "/ok.mp3" {
            Reply::range((*valid_body).clone(), hit).header("x-audio-quality", "hq")
        } else {
            Reply::status(404)
        }
    })
    .await;

    let rig = fixture("reel-invalid-fallback");
    let req = Request {
        urn: URN.to_string(),
        urls: vec![good_api.url("/tracks/soundcloud%3Atracks%3A777/stream?hq=true&quality=hq")],
        download_urls: Vec::new(),
        storage_urls: vec![bad_storage.url("/bad.m4a")],
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Hq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };

    let PlaybackSource::Live(stream) = rig.cache.open_playback_request(req).await.unwrap() else {
        panic!("expected live fallback stream");
    };
    assert_eq!(stream.source(), DownloadSource::Api);
    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *valid);
}

#[tokio::test]
async fn active_live_reel_coalesces_second_reader_and_ensure() {
    let payload = Arc::new(m4a_payload(400 * 1024));
    let body = payload.clone();
    let hits = Arc::new(AtomicUsize::new(0));
    let counted = hits.clone();
    let server = Server::start(move |_| {
        counted.fetch_add(1, Ordering::SeqCst);
        Reply::body((*body).clone()).rate_bps(256 * 1024)
    })
    .await;
    let rig = fixture("reel-coalesce");
    let req = storage_request(vec![server.url("/track.m4a")]);

    let PlaybackSource::Live(first) = rig.cache.open_playback_request(req.clone()).await.unwrap()
    else {
        panic!("expected live stream");
    };
    let PlaybackSource::Live(second) = rig.cache.open_playback_request(req.clone()).await.unwrap()
    else {
        panic!("expected attached second live stream");
    };

    let ensured = rig.cache.ensure_cached(req).await.unwrap();
    let path1 = first.on_complete().await.unwrap();
    let path2 = second.on_complete().await.unwrap();
    assert_eq!(path1, path2);
    assert_eq!(ensured.path, path1.to_string_lossy());
    assert_eq!(hits.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn read_at_respects_cancel_flag_while_waiting_for_bytes() {
    let (gate_tx, gate_rx) = watch::channel(false);
    let payload = Arc::new(m4a_payload(TWO_MB));
    let body = payload.clone();
    let server = Server::start(move |hit| {
        let reply = Reply::range((*body).clone(), hit);
        match range_span(hit) {
            Some((0, _)) => reply,
            _ => reply.wait_on(gate_rx.clone()),
        }
    })
    .await;
    let rig = fixture("reel-cancel-read");

    let PlaybackSource::Live(stream) = rig
        .cache
        .open_playback_request(storage_request(vec![server.url("/track.m4a")]))
        .await
        .unwrap()
    else {
        panic!("expected live stream");
    };
    let stream = Arc::new(stream);
    let cancel = Arc::new(AtomicBool::new(false));
    let cancel_worker = cancel.clone();
    let reader = stream.clone();
    let read_task = tokio::task::spawn_blocking(move || {
        let mut buf = [0u8; 1024];
        reader.read_at(1_500_000, &mut buf, &cancel_worker)
    });
    tokio::time::sleep(Duration::from_millis(80)).await;
    cancel.store(true, Ordering::Release);
    let err = read_task.await.unwrap().unwrap_err();
    assert_eq!(err.kind(), std::io::ErrorKind::Interrupted);
    let _ = gate_tx.send(true);
}

#[tokio::test]
async fn api_stream_remints_ticket_on_401_during_range_continuation() {
    let payload = Arc::new(mp3_payload(512 * 1024));
    let body = payload.clone();
    let mints = Arc::new(AtomicUsize::new(0));
    let mints_srv = mints.clone();
    let server = Server::start(move |hit| {
        if hit.path.starts_with("/tracks/") {
            let n = mints_srv.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                Reply::redirect("/stream-v1")
            } else {
                Reply::redirect("/stream-v2")
            }
        } else if hit.path == "/stream-v1" {
            match range_span(hit) {
                Some((0, _)) => Reply::range((*body).clone(), hit).header("x-audio-quality", "hq"),
                _ => Reply::status(401),
            }
        } else if hit.path == "/stream-v2" {
            Reply::range((*body).clone(), hit).header("x-audio-quality", "hq")
        } else {
            Reply::status(404)
        }
    })
    .await;
    let rig = fixture("reel-api-remint");
    let req = Request {
        urn: URN.to_string(),
        urls: vec![server.url("/tracks/soundcloud%3Atracks%3A777/stream?hq=true&quality=hq")],
        download_urls: Vec::new(),
        storage_urls: Vec::new(),
        quality: PlaybackQuality::Hq,
        storage_quality: PlaybackQuality::Sq,
        liked: false,
        expected_duration_ms: None,
        priority: Priority::Playback,
    };

    let PlaybackSource::Live(stream) = rig.cache.open_playback_request(req).await.unwrap() else {
        panic!("expected live stream");
    };
    let committed = stream.on_complete().await.unwrap();
    assert_eq!(std::fs::read(&committed).unwrap(), *payload);
    assert_eq!(mints.load(Ordering::SeqCst), 2);
}
