use std::num::NonZero;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use tokio::time::timeout;

use super::*;
use crate::decode::Input;
use crate::testing::wav;

const BOUND: Duration = Duration::from_secs(3);

#[tokio::test]
async fn seek_finishes_during_output_switches_and_shutdown() {
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    engine.set_volume(0.0);
    engine.simulate_outputs(&["speakers", "headset"]);
    engine
        .load(Input::Bytes(wav(10.0, 440.0, 0.3)), LoadOptions::default())
        .await
        .unwrap();

    let switcher = engine.clone();
    let switch_task = tokio::spawn(async move {
        for i in 0..8 {
            let target = if i % 2 == 0 { "headset" } else { "speakers" };
            let _ = switcher.set_output_device(Some(target.into())).await;
        }
    });

    let seeker = engine.clone();
    let seek_task = tokio::task::spawn_blocking(move || {
        for step in 1..=8 {
            seeker.seek(step as f64).unwrap();
        }
        Instant::now()
    });

    let landed = timeout(BOUND, async {
        switch_task.await.unwrap();
        seek_task.await.unwrap()
    })
    .await
    .expect("seek during output switch hung");
    let played = landed.elapsed().as_secs_f64();
    let drift = engine.position() - 8.0;
    assert!(
        drift > -0.5 && drift < 0.5 + played,
        "position after the last seek: drift={drift} played={played}"
    );
}

#[tokio::test]
async fn paused_seek_is_not_undone_by_concurrent_output_switches() {
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    engine.set_volume(0.0);
    engine.simulate_outputs(&["speakers", "headset"]);
    let paused = LoadOptions {
        start_paused: true,
        ..LoadOptions::default()
    };
    engine
        .load(Input::Bytes(wav(10.0, 440.0, 0.3)), paused)
        .await
        .unwrap();

    let switcher = engine.clone();
    let switch_task = tokio::spawn(async move {
        for i in 0..16 {
            let target = if i % 2 == 0 { "headset" } else { "speakers" };
            switcher
                .set_output_device(Some(target.into()))
                .await
                .unwrap();
        }
    });

    let seeker = engine.clone();
    let seek_task = tokio::task::spawn_blocking(move || {
        for step in 1..=8 {
            seeker.seek(step as f64).unwrap();
        }
    });

    timeout(BOUND, async {
        switch_task.await.unwrap();
        seek_task.await.unwrap();
    })
    .await
    .expect("paused seek during output switch hung");

    let pos = engine.position();
    assert!(
        (pos - 8.0).abs() < 0.05,
        "output switch undid paused seek: pos={pos}"
    );
    assert!(!engine.is_playing());
}

#[tokio::test]
async fn in_flight_seek_is_not_undone_by_concurrent_output_switch() {
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    engine.set_volume(0.0);
    engine.simulate_outputs(&["speakers", "headset"]);
    let (mixer, mut out) =
        rodio::mixer::mixer(NonZero::new(2).unwrap(), NonZero::new(44_100).unwrap());
    *engine.core.mixer.lock().unwrap() = mixer;

    engine
        .load(Input::Bytes(wav(10.0, 440.0, 0.3)), LoadOptions::default())
        .await
        .unwrap();
    for _ in 0..512 * 2 {
        let _ = out.next();
    }

    let (seek_tx, seek_rx) = mpsc::channel();
    let seeker = engine.clone();
    std::thread::spawn(move || {
        let _ = seek_tx.send(seeker.seek(8.0));
    });

    let deadline = Instant::now() + BOUND;
    loop {
        if engine.core.transport.try_lock().is_err() {
            break;
        }
        assert!(Instant::now() < deadline, "seek never entered transport");
        std::thread::yield_now();
    }

    let (started_tx, started_rx) = mpsc::channel();
    let (switch_tx, switch_rx) = mpsc::channel();
    let switcher = engine.clone();
    std::thread::spawn(move || {
        let _ = started_tx.send(());
        let _ = switch_tx.send(switcher.reload_current_track());
    });
    started_rx.recv_timeout(BOUND).unwrap();

    loop {
        assert!(Instant::now() < deadline, "in-flight seek timed out");
        let _ = out.next();
        let _ = out.next();
        match seek_rx.try_recv() {
            Ok(result) => {
                result.unwrap();
                break;
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => panic!("seek thread exited without a reply"),
        }
    }
    switch_rx
        .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        .expect("reload_current_track hung")
        .unwrap();

    let pos = engine.position();
    assert!(
        (pos - 8.0).abs() < 0.1,
        "output switch undid in-flight seek: pos={pos}"
    );
}
