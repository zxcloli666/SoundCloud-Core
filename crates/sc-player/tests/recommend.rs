mod common;

use std::time::{Duration, Instant};

use common::{Script, rig, wave, wave_path};
use sc_api::Call;
use sc_api::testing::Reply;
use sc_player::{WaveAsk, WaveSeed};

#[tokio::test]
async fn a_wave_fetch_waits_for_taste_writes_in_flight() {
    let script = Script::default()
        .on(
            "/events",
            [Reply::json(200, "{}").after(Duration::from_millis(300))],
        )
        .on(&wave_path(1), [wave([2, 3])]);
    let rig = rig(script).await;
    rig.player.send_taste(Call::post("/events"));
    let began = Instant::now();
    let ask = WaveAsk {
        seed: WaveSeed::Track("soundcloud:tracks:1".into()),
        cursor: None,
        limit: 5,
        moments: false,
    };
    let batch = rig.player.wave(ask).await;
    assert!(began.elapsed() >= Duration::from_millis(250));
    let ids: Vec<i64> = batch.tracks.iter().map(|track| track.id).collect();
    assert_eq!(ids, vec![2, 3]);
    assert_eq!(rig.hits("/events"), 1);
}

#[tokio::test]
async fn a_wave_fetch_gives_up_waiting_after_two_seconds() {
    let script = Script::default()
        .on(
            "/events",
            [Reply::json(200, "{}").after(Duration::from_secs(600))],
        )
        .on(&wave_path(1), [wave([2])]);
    let rig = rig(script).await;
    rig.player.send_taste(Call::post("/events"));
    let began = Instant::now();
    let ask = WaveAsk {
        seed: WaveSeed::Track("soundcloud:tracks:1".into()),
        cursor: None,
        limit: 5,
        moments: false,
    };
    assert_eq!(rig.player.wave(ask).await.tracks.len(), 1);
    let waited = began.elapsed();
    assert!(waited >= Duration::from_millis(1900) && waited < Duration::from_secs(5));
}
