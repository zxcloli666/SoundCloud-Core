use std::time::{Duration, Instant};

use sc_audio::effects::Settings as FxSettings;
use sc_player::PitchMode;

use super::rig::SteppingRig;
use super::step_config;
use super::wav::{make_track, make_wav, unix_ms_f64};

#[allow(clippy::too_many_arguments)]
async fn check_steady_case(
    label: &str,
    buf: u32,
    sr: u32,
    stereo: bool,
    rate: f64,
    mode: PitchMode,
    pitch: f64,
    fx: FxSettings,
) {
    let wav = make_wav(10.0, sr, stereo, 0.0);
    let rig = SteppingRig::start(step_config(buf, 20_480, 3), vec![(1, wav)]).await;
    rig.engine.set_premium(true);
    rig.engine.set_effects(fx);
    rig.player.set_speed(rate, pitch, mode);
    rig.player.set_volume(0.0);
    rig.player.play(make_track(1, 10.0), None, None);
    rig.wait_playing(1).await;

    tokio::time::sleep(Duration::from_millis(550)).await;
    let win_start = Instant::now();
    let win_start_unix = unix_ms_f64();
    tokio::time::sleep(Duration::from_millis(1600)).await;
    let win_end = Instant::now();
    rig.wait_ticks_past(win_end).await;

    let buf_secs = f64::from(buf) / 48_000.0;
    let pubs = rig.check_window(
        win_start,
        win_end,
        win_start_unix,
        10.0,
        buf_secs * rate,
        label,
    );
    assert!(pubs <= 2, "{label}: too many clock publishes {pubs}");
    rig.engine.stop();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_1x() {
    check_steady_case(
        "mac2048_1.0",
        2048,
        44_100,
        true,
        1.0,
        PitchMode::Auto,
        0.0,
        FxSettings::default(),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_linux4096_1x() {
    check_steady_case(
        "linux4096_1.0",
        4096,
        44_100,
        true,
        1.0,
        PitchMode::Auto,
        0.0,
        FxSettings::default(),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_0_8x() {
    check_steady_case(
        "mac2048_0.8x",
        2048,
        44_100,
        true,
        0.8,
        PitchMode::Auto,
        0.0,
        FxSettings::default(),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_1_25x() {
    check_steady_case(
        "mac2048_1.25x",
        2048,
        44_100,
        true,
        1.25,
        PitchMode::Auto,
        0.0,
        FxSettings::default(),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_pitch_manual() {
    check_steady_case(
        "mac2048_pitch_manual",
        2048,
        44_100,
        true,
        0.8,
        PitchMode::Manual,
        3.0,
        FxSettings::default(),
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_slowed_reverb() {
    let fx_all = FxSettings {
        reverb: 0.45,
        room: 0.75,
        warmth: 0.65,
        eight_d: true,
        eight_d_hz: 0.15,
        bass_db: 6.0,
    };
    check_steady_case(
        "mac2048_slowed_reverb",
        2048,
        44_100,
        true,
        0.85,
        PitchMode::Auto,
        0.0,
        fx_all,
    )
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn steady_mac2048_8khz_soak() {
    check_steady_case(
        "mac2048_8khz_soak",
        2048,
        8_000,
        false,
        1.0,
        PitchMode::Auto,
        0.0,
        FxSettings::default(),
    )
    .await;
}
