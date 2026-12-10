use crate::common;

use std::time::Duration;

use common::{Script, rig_with, settle, timing, wave, wave_path};
use sc_api::Call;
use sc_api::testing::{Gate, Reply};
use sc_player::{Timing, WaveAsk, WaveSeed};

fn ask() -> WaveAsk {
    WaveAsk {
        seed: WaveSeed::Track("soundcloud:tracks:1".into()),
        cursor: None,
        limit: 5,
        moments: false,
    }
}

#[tokio::test]
async fn a_wave_fetch_waits_for_taste_writes_in_flight() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/events", [Reply::json(200, "{}").until(&gate)])
        .on(&wave_path(1), [wave([2, 3])]);
    let timing = Timing {
        taste_wait: Duration::from_secs(600),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.send_taste(Call::post("/events"));
    let player = rig.player.clone();
    let fetch = tokio::spawn(async move { player.wave(ask()).await });
    settle("taste write sent", || rig.hits("/events") == 1).await;
    assert_eq!(rig.hits(&wave_path(1)), 0);
    assert!(!fetch.is_finished());
    gate.open();
    let batch = fetch.await.unwrap();
    let ids: Vec<i64> = batch.tracks.iter().map(|track| track.id).collect();
    assert_eq!(ids, vec![2, 3]);
    assert_eq!(rig.hits(&wave_path(1)), 1);
}

#[tokio::test]
async fn a_wave_fetch_stops_waiting_for_a_stuck_taste_write() {
    let gate = Gate::closed();
    let script = Script::default()
        .on("/events", [Reply::json(200, "{}").until(&gate)])
        .on(&wave_path(1), [wave([2])]);
    let timing = Timing {
        taste_wait: Duration::from_millis(50),
        ..timing()
    };
    let rig = rig_with(script, timing).await;
    rig.player.send_taste(Call::post("/events"));
    assert_eq!(rig.player.wave(ask()).await.tracks.len(), 1);
    assert_eq!(rig.hits("/events"), 1);
}
