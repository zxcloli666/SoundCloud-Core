use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_app::{Change, Scope};
use sc_player::{CLOCK_KEY, SPECTRUM_STREAM};
use serde_json::json;
use tokio::time::timeout;

use crate::rig::{rig, shelf, track, until};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clock_and_spectrum_sleep_while_not_drawing_while_playback_keeps_going() {
    let rig = rig(shelf(&[(1, 6.0), (2, 10.0)])).await;
    rig.sign_in().await;
    rig.app
        .dispatch("settings.patch", json!({ "crossfade_sec": 1 }))
        .await
        .unwrap();

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(80)).await;
    assert!(!rig.app.drawing());

    let mut spectrum = rig.app.listen(Scope::Main, SPECTRUM_STREAM).unwrap();
    let mut changes = rig.app.store().bus().subscribe();
    let clock_writes = Arc::new(AtomicUsize::new(0));
    let count = clock_writes.clone();
    let counter = tokio::spawn(async move {
        while let Ok(change) = changes.recv().await {
            if let Change::Slice(slice) = change
                && slice.key.as_ref() == CLOCK_KEY
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });

    rig.play(&[track(1, 6.0), track(2, 10.0)]);
    until("track 1 playing", || rig.playing_file(1)).await;
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let in_memory = rig.player.clock();
    assert!(in_memory.playing);
    assert!(rig.player.position() > 0.5);

    rig.player.seek(4.5);
    until("crossfade to track 2", || rig.playing_file(2)).await;

    rig.player.sleep_for(Duration::from_millis(500));
    until("sleep timer pauses playback", || {
        !rig.player.now().playing && !rig.engine.is_playing()
    })
    .await;

    assert_eq!(clock_writes.load(Ordering::SeqCst), 0);
    assert!(!rig.engine.spectrum_running());
    assert!(
        timeout(Duration::from_millis(120), spectrum.next())
            .await
            .is_err()
    );
    counter.abort();

    rig.player.resume();
    rig.app.set_surface("app", true);
    until("clock catches up on show", || {
        rig.app
            .store()
            .get(CLOCK_KEY)
            .is_some_and(|s| s.value["playing"] == true)
    })
    .await;

    let frame = timeout(Duration::from_secs(5), spectrum.next())
        .await
        .expect("spectrum resumes on show")
        .unwrap();
    assert_eq!(frame.len(), sc_audio::NUM_BINS * 4);
    assert!(rig.engine.spectrum_running());
}
