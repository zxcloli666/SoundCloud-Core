use std::collections::VecDeque;
use std::f32::consts::PI;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder, endpoints, net};
use sc_app::{App, Scope};
use sc_audio_fp::{LEVEL_FRAME_BYTES, LevelFrame};
use sc_model::{Track, User};
use sc_player::{Player, Timing};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::mpsc;
use ts_rs::TS;

use super::*;

struct FakeCapturePort {
    caps: CaptureCaps,
    mode: FakeCaptureMode,
}

enum FakeCaptureMode {
    Tone,
    PermissionDenied,
}

fn synth_chunk(start_idx: usize, chunk_len: usize, sr: u32) -> Vec<f32> {
    let chords = [
        [320.0_f32, 740.0, 1750.0, 3900.0],
        [440.0, 990.0, 2350.0, 4450.0],
        [370.0, 830.0, 1980.0, 4150.0],
    ];
    let mut samples = Vec::with_capacity(chunk_len);
    for i in 0..chunk_len {
        let idx = start_idx + i;
        let chord = chords[(idx / 4_000) % chords.len()];
        let env = (PI * ((idx % 4_000) as f32 / 4_000.0)).sin().powf(0.5);
        let t = idx as f32 / sr as f32;
        let val: f32 = chord
            .iter()
            .map(|&f| (2.0 * PI * f * t).sin() * 0.22)
            .sum::<f32>()
            * env;
        samples.push(val);
    }
    samples
}

impl AudioCapturePort for FakeCapturePort {
    fn capabilities(&self) -> CaptureCaps {
        self.caps
    }

    fn open(&self, _source: CaptureSource) -> Result<Box<dyn CaptureStream>, CaptureError> {
        match self.mode {
            FakeCaptureMode::PermissionDenied => Err(CaptureError::PermissionDenied),
            FakeCaptureMode::Tone => {
                let (tx, rx) = mpsc::channel(64);
                tokio::spawn(async move {
                    let sr = 16_000u32;
                    let chunk_len = 1600usize;
                    let mut idx = 0usize;
                    for _ in 0..80 {
                        let samples = synth_chunk(idx, chunk_len, sr);
                        idx += chunk_len;
                        if tx
                            .send(PcmChunk {
                                samples,
                                sample_rate: sr,
                                channels: 1,
                            })
                            .await
                            .is_err()
                        {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                });
                Ok(Box::new(ChannelCaptureStream::new(rx)))
            }
        }
    }

    fn open_settings(&self, _kind: CaptureSource) -> Result<(), CaptureError> {
        Ok(())
    }
}

fn sample_track(id: i64, title: &str) -> Track {
    Track {
        id,
        urn: format!("soundcloud:tracks:{id}"),
        title: title.to_string(),
        duration: 180_000,
        full_duration: Some(180_000),
        artwork_url: None,
        permalink_url: None,
        waveform_url: None,
        genre: Some("Electronic".to_string()),
        tag_list: None,
        description: None,
        language: None,
        release_year: Some(2025),
        release_date: None,
        created_at: None,
        last_modified: None,
        sharing: None,
        comment_count: None,
        playback_count: None,
        likes_count: None,
        favoritings_count: None,
        reposts_count: None,
        user_favorite: None,
        user_superlike: None,
        publisher_metadata: None,
        user: User {
            id: 7,
            urn: "soundcloud:users:7".to_string(),
            username: "Artist".to_string(),
            avatar_url: None,
            banner_url: None,
            permalink_url: None,
            verified: None,
            country_code: None,
            city: None,
            description: None,
            followers_count: None,
            followings_count: None,
            track_count: None,
            playlist_count: None,
            public_favorites_count: None,
            likes_count: None,
        },
        enrichment: None,
        highlight: None,
        videos: None,
        scd_meta: None,
    }
}

async fn queued_server(replies: Vec<Reply>) -> Server {
    let queue = Arc::new(Mutex::new(VecDeque::from(replies)));
    Server::start(move |hit| {
        if hit.path != "/recognize" {
            return Reply::json(204, "");
        }
        let mut q = queue.lock().unwrap();
        q.pop_front()
            .unwrap_or_else(|| Reply::json(200, r#"{"status":"no_match"}"#))
    })
    .await
}

async fn setup_app(
    server: &Server,
    capture: Arc<dyn AudioCapturePort>,
    timing: RecognizeTiming,
) -> (TempDir, App, Player, Recognize) {
    let dir = TempDir::new().unwrap();
    let mut builder = app_builder(dir.path());
    let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current());
    let net_client = net(dir.path());
    let api = Api::new(
        net_client,
        endpoints(&server.base, &server.base, &server.base),
    );
    let settings = sc_settings::register(&mut builder, &store, Some("en")).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let deps = RecognizeDeps {
        api,
        auth,
        player: player.clone(),
        settings,
        capture,
        timing,
    };
    let recognize = register(&mut builder, &store, deps).unwrap();
    let app = builder.build();
    (dir, app, player, recognize)
}

fn fast_timing() -> RecognizeTiming {
    RecognizeTiming {
        probe_at_ms: [1_000, 2_000, 3_000],
        max_duration_ms: 6_000,
        level_interval: Duration::from_millis(10),
        elapsed_tick: Duration::from_millis(20),
        request_timeout: Duration::from_secs(5),
    }
}

async fn wait_for_phase(recognize: &Recognize, target: RecognizePhase) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while tokio::time::Instant::now() < deadline {
        if recognize.state().phase == target {
            return;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    panic!(
        "timed out waiting for phase {:?}, got {:?}",
        target,
        recognize.state()
    );
}

#[tokio::test]
async fn progressive_retry_then_match_persists_history_and_keeps_player_paused() {
    let found_track = sample_track(42, "Night Drive");
    let match_body = json!({
        "status": "matched",
        "match": {
            "title": "Night Drive",
            "artist": "Artist",
            "source": "hybrid",
            "offset_ms": 1200,
            "track": found_track,
        }
    });
    let server = queued_server(vec![
        Reply::json(200, r#"{"status":"retry","retry_after_ms":300}"#),
        Reply::json(200, &match_body.to_string()),
        Reply::json(200, &match_body.to_string()),
    ])
    .await;

    let capture = Arc::new(FakeCapturePort {
        caps: CaptureCaps {
            mic: true,
            system_audio: true,
            system_audio_needs_permission: false,
        },
        mode: FakeCaptureMode::Tone,
    });
    let (_dir, app, player, recognize) = setup_app(&server, capture, fast_timing()).await;

    player.play(sample_track(1, "Old Track"), None, None);
    assert!(player.now().playing);

    let mut level_rx = app.listen(Scope::Main, LEVEL_STREAM).unwrap();

    app.dispatch("recognize.start", json!({ "source": "system" }))
        .await
        .unwrap();
    assert!(!player.now().playing);

    let level_frame = tokio::time::timeout(Duration::from_secs(2), level_rx.next())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(level_frame.len(), LEVEL_FRAME_BYTES);
    let parsed_level = LevelFrame::from_le_bytes(&level_frame).unwrap();
    assert!(parsed_level.rms.is_finite());

    wait_for_phase(&recognize, RecognizePhase::Matched).await;
    assert!(!player.now().playing);

    let state = recognize.state();
    assert_eq!(state.attempt, 2);
    assert_eq!(state.result.as_ref().unwrap().title, "Night Drive");
    assert_eq!(recognize.history().items.len(), 1);

    let hits: Vec<_> = server
        .hits()
        .into_iter()
        .filter(|h| h.path == "/recognize")
        .collect();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].method, "POST");
    assert_eq!(hits[0].path, "/recognize");
    let first_req: Value = serde_json::from_str(&hits[0].body).unwrap();
    assert_eq!(first_req["attempt"], 1);
    assert_eq!(first_req["locale"], "en");
    assert!(first_req["local_fp"].as_str().is_some());

    app.dispatch("recognize.start", json!({ "source": "mic" }))
        .await
        .unwrap();
    wait_for_phase(&recognize, RecognizePhase::Matched).await;
    assert_eq!(recognize.history().items.len(), 1);
    assert_eq!(
        recognize.history().items[0].capture_source,
        CaptureSource::Mic
    );

    let item_id = recognize.history().items[0].id.clone();
    app.dispatch("recognize.history_remove", json!({ "id": item_id }))
        .await
        .unwrap();
    assert!(recognize.history().items.is_empty());

    app.dispatch("recognize.clear_result", Value::Null)
        .await
        .unwrap();
    assert_eq!(recognize.state().phase, RecognizePhase::Idle);
    assert!(recognize.state().result.is_none());
}

#[tokio::test]
async fn stop_cancels_session_and_resumes_paused_player() {
    let server = queued_server(Vec::new()).await;
    let capture = Arc::new(FakeCapturePort {
        caps: CaptureCaps {
            mic: true,
            system_audio: false,
            system_audio_needs_permission: false,
        },
        mode: FakeCaptureMode::Tone,
    });
    let (_dir, app, player, recognize) =
        setup_app(&server, capture, RecognizeTiming::default()).await;

    player.play(sample_track(2, "Paused Track"), None, None);
    assert!(player.now().playing);

    app.dispatch("recognize.start", json!({ "source": "mic" }))
        .await
        .unwrap();
    assert!(!player.now().playing);
    assert_eq!(recognize.state().phase, RecognizePhase::Listening);

    app.dispatch("recognize.stop", Value::Null).await.unwrap();
    assert_eq!(recognize.state().phase, RecognizePhase::Idle);
    assert!(player.now().playing);
}

#[tokio::test]
async fn push_mode_and_no_match_resume_player() {
    let server = queued_server(vec![
        Reply::json(200, r#"{"status":"retry","retry_after_ms":300}"#),
        Reply::json(200, r#"{"status":"retry","retry_after_ms":300}"#),
        Reply::json(200, r#"{"status":"no_match"}"#),
    ])
    .await;
    let (_dir, _app, player, recognize) =
        setup_app(&server, Arc::new(NoCapturePort), fast_timing()).await;

    player.play(sample_track(4, "Resume Me"), None, None);
    recognize.start_push(CaptureSource::System);
    assert!(!player.now().playing);

    for step in 0..35 {
        let samples = synth_chunk(step * 1_600, 1_600, 16_000);
        recognize.push_pcm_f32(&samples, 16_000, 1);
        tokio::time::sleep(Duration::from_millis(8)).await;
    }

    wait_for_phase(&recognize, RecognizePhase::NoMatch).await;
    assert_eq!(recognize.state().attempt, 3);
    assert!(player.now().playing);
}

#[tokio::test]
async fn permission_denied_sets_error_and_resumes_player() {
    let server = queued_server(Vec::new()).await;
    let capture = Arc::new(FakeCapturePort {
        caps: CaptureCaps {
            mic: true,
            system_audio: true,
            system_audio_needs_permission: true,
        },
        mode: FakeCaptureMode::PermissionDenied,
    });
    let (_dir, app, player, recognize) = setup_app(&server, capture, fast_timing()).await;

    player.play(sample_track(3, "Playing Track"), None, None);
    assert!(player.now().playing);

    app.dispatch("recognize.start", json!({ "source": "system" }))
        .await
        .unwrap();
    let state = recognize.state();
    assert_eq!(state.phase, RecognizePhase::Error);
    assert_eq!(state.error_code.as_deref(), Some("permission_denied"));
    assert!(
        state
            .error_message
            .as_deref()
            .is_some_and(|m| !m.is_empty())
    );
    assert!(player.now().playing);
}

fn make_wav_16k(seconds: f32) -> Vec<u8> {
    let sample_rate: u32 = 16_000;
    let total = (seconds * sample_rate as f32) as usize;
    let data_bytes = (total * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_bytes as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_bytes.to_le_bytes());
    for i in 0..total {
        let t = i as f32 / sample_rate as f32;
        let v = (2.0 * std::f32::consts::PI * 440.0 * t).sin() * 0.4;
        let s = (v * i16::MAX as f32) as i16;
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

#[tokio::test]
async fn start_file_decodes_audio_matches_and_records_history() {
    let server = queued_server(vec![Reply::json(
        200,
        r#"{
            "status": "matched",
            "match": {
                "title": "File Song",
                "artist": "Local Artist",
                "source": "local",
                "confidence": 0.92
            }
        }"#,
    )])
    .await;
    let (dir, app, _player, recognize) =
        setup_app(&server, Arc::new(NoCapturePort), fast_timing()).await;
    let audio_path = dir.path().join("clip.wav");
    std::fs::write(&audio_path, make_wav_16k(2.0)).unwrap();

    app.dispatch(
        "recognize.start_file",
        json!({ "path": audio_path.to_string_lossy() }),
    )
    .await
    .unwrap();

    wait_for_phase(&recognize, RecognizePhase::Matched).await;
    let state = recognize.state();
    assert_eq!(state.source, CaptureSource::File);
    assert_eq!(
        state.result.as_ref().map(|m| m.title.as_str()),
        Some("File Song")
    );
    assert_eq!(recognize.history().items.len(), 1);
    assert_eq!(
        recognize.history().items[0].capture_source,
        CaptureSource::File
    );
}

#[tokio::test]
async fn start_file_missing_path_reports_decode_error() {
    let server = queued_server(Vec::new()).await;
    let (_dir, app, _player, recognize) =
        setup_app(&server, Arc::new(NoCapturePort), fast_timing()).await;

    app.dispatch(
        "recognize.start_file",
        json!({ "path": "/nonexistent/recognize-missing.wav" }),
    )
    .await
    .unwrap();

    wait_for_phase(&recognize, RecognizePhase::Error).await;
    assert_eq!(
        recognize.state().error_code.as_deref(),
        Some("file_decode_failed")
    );
}

#[tokio::test]
async fn start_file_short_clip_reports_network_error_on_server_failure() {
    let server = queued_server(vec![Reply::json(500, r#"{"error":"internal"}"#)]).await;
    let (dir, app, _player, recognize) =
        setup_app(&server, Arc::new(NoCapturePort), fast_timing()).await;
    let audio_path = dir.path().join("short.wav");
    std::fs::write(&audio_path, make_wav_16k(2.0)).unwrap();

    app.dispatch(
        "recognize.start_file",
        json!({ "path": audio_path.to_string_lossy() }),
    )
    .await
    .unwrap();

    wait_for_phase(&recognize, RecognizePhase::Error).await;
    assert_eq!(
        recognize.state().error_code.as_deref(),
        Some("network_error")
    );
}

#[test]
fn ts_types_export_cleanly() {
    let cfg = ts_rs::Config::default();
    let _ = RecognizeState::decl(&cfg);
    let _ = RecognizeHistory::decl(&cfg);
    let _ = RecognizeNotice::decl(&cfg);
    let _ = RecognizeStartArgs::decl(&cfg);
    let _ = RecognizeFileArgs::decl(&cfg);
    let _ = RecognizeHistoryRemoveArgs::decl(&cfg);
    let _ = RecognizeOpenSettingsArgs::decl(&cfg);
}
