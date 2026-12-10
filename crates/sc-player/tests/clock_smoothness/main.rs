mod deadband;
mod rig;
mod steady;
mod wav;

use std::time::{Duration, Instant};

use sc_audio::StepConfig;
use sc_player::RepeatMode;
use serde_json::json;

use rig::SteppingRig;
use wav::{make_track, make_wav, unix_ms_f64};

fn step_config(buf: u32, latency: u32, jitter_ms: u32) -> StepConfig {
    StepConfig {
        channels: 2,
        sample_rate: 48_000,
        buffer_frames: buf,
        latency_frames: latency,
        jitter_ms,
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn room_rate_nudge_publishes_effective_rate_without_sawtooth() {
    let wav = make_wav(12.0, 44_100, true, 0.0);
    let rig = SteppingRig::start(step_config(2048, 20_480, 2), vec![(1, wav)]).await;
    rig.player.set_volume(0.0);
    rig.player.play(make_track(1, 12.0), None, None);
    rig.wait_playing(1).await;

    for nudge in [1.04f64, 0.96f64] {
        rig.player.set_rate_nudge(nudge);
        tokio::time::sleep(Duration::from_millis(550)).await;
        assert_eq!(rig.player.now().rate, 1.0);
        assert!((rig.current_clock().rate - nudge).abs() < 0.08);

        let win_start = Instant::now();
        let win_start_unix = unix_ms_f64();
        tokio::time::sleep(Duration::from_millis(1600)).await;
        let win_end = Instant::now();
        rig.wait_ticks_past(win_end).await;

        let label = format!("nudge_{nudge:.2}");
        let pubs = rig.check_window(
            win_start,
            win_end,
            win_start_unix,
            12.0,
            2048.0 / 48_000.0 * nudge,
            &label,
        );
        assert!(pubs <= 2, "{label}: too many clock publishes {pubs}");
    }
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn discontinuities_snap_slider_on_first_frame() {
    let wavs = vec![
        (1, make_wav(8.0, 44_100, true, 0.0)),
        (2, make_wav(6.0, 44_100, true, 0.0)),
        (3, make_wav(6.0, 44_100, true, 2.5)),
        (4, make_wav(1.2, 44_100, true, 0.0)),
    ];
    let rig = SteppingRig::start(step_config(2048, 2048, 2), wavs).await;
    rig.player.set_volume(0.0);
    let tracks = vec![
        make_track(1, 8.0),
        make_track(2, 6.0),
        make_track(3, 6.0),
        make_track(4, 1.2),
    ];
    rig.player.play(tracks[0].clone(), Some(tracks), None);
    rig.wait_playing(1).await;
    tokio::time::sleep(Duration::from_millis(250)).await;

    rig.player.seek(4.0);
    let after_seek = rig.current_clock();
    assert!(
        (after_seek.pos - 4.0).abs() < 0.05,
        "after_seek={after_seek:?}"
    );

    rig.player.pause();
    let paused = rig.current_clock();
    assert!(!paused.playing, "paused={paused:?}");
    tokio::time::sleep(Duration::from_millis(180)).await;
    let after_pause = rig.current_clock();
    assert!(
        (after_pause.pos - paused.pos).abs() < 0.05,
        "paused={paused:?} after_pause={after_pause:?} engine_pos={:.4} engine_playing={}",
        rig.engine.position(),
        rig.engine.is_playing()
    );

    rig.player.resume();
    for _ in 0..40 {
        if rig.current_clock().playing {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(rig.current_clock().playing);

    rig.player.room_align(1.5);
    assert!((rig.current_clock().pos - 1.5).abs() < 0.05);

    rig.player.seek(0.4);
    rig.player.ab_cycle(0.4);
    rig.player.ab_cycle(0.95);
    let mut looped = false;
    for _ in 0..80 {
        tokio::time::sleep(Duration::from_millis(40)).await;
        if rig.engine.position() < 0.7 && rig.current_clock().pos <= 0.6 {
            looped = true;
            break;
        }
    }
    assert!(looped, "ab loop did not jump clock");
    rig.player.ab_clear();

    rig.app
        .dispatch("settings.patch", json!({ "crossfadeSec": 1 }))
        .await
        .unwrap();
    for _ in 0..80 {
        if rig.cache.get_cache_entry("soundcloud:tracks:2").is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    rig.player.seek(6.4);
    rig.wait_playing(2).await;
    assert!(rig.current_clock().pos < 1.0);

    rig.app
        .dispatch(
            "settings.patch",
            json!({ "crossfadeSec": 0, "skipSilence": true }),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(60)).await;
    rig.player.next();
    rig.wait_playing(3).await;
    let mut skipped = false;
    for _ in 0..80 {
        if rig.current_clock().pos >= 2.0 {
            skipped = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(skipped, "silence skip did not advance clock");

    rig.app
        .dispatch("settings.patch", json!({ "skipSilence": false }))
        .await
        .unwrap();
    rig.player.next();
    rig.wait_playing(4).await;
    rig.player.set_repeat(RepeatMode::One);
    let seq_before = rig.player.now().play_seq;
    for _ in 0..100 {
        if rig.player.now().play_seq > seq_before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(40)).await;
    }
    assert!(rig.player.now().play_seq > seq_before);
    rig.wait_playing(4).await;
    assert!(rig.current_clock().pos < 0.5);

    rig.engine.stop();
}
