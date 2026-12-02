use std::time::Duration;

use sc_app::Scope;
use tokio::time::timeout;

use crate::rig::{rig, shelf, track, until};

const STREAM: &str = "player.spectrum";

fn bins(frame: &[u8]) -> Vec<f32> {
    frame
        .as_chunks::<4>()
        .0
        .iter()
        .map(|bytes| f32::from_le_bytes(*bytes))
        .collect()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_spectrum_is_computed_only_while_a_client_listens() {
    let rig = rig(shelf(&[(1, 20.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 20.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    tokio::time::sleep(Duration::from_millis(400)).await;
    assert!(!rig.engine.spectrum_running());

    let mut listener = rig.app.listen(Scope::Main, STREAM).unwrap();
    let frame = timeout(Duration::from_secs(5), listener.next())
        .await
        .expect("no frame came")
        .unwrap();
    assert_eq!(frame.len(), sc_audio::NUM_BINS * 4);
    let values = bins(&frame);
    assert!(values.iter().all(|bin| bin.is_finite()));
    assert!(values.iter().any(|bin| *bin > 0.05));
    assert!(rig.engine.spectrum_running());

    drop(listener);
    until("the analyser stops", || !rig.engine.spectrum_running()).await;

    let mut again = rig.app.listen(Scope::Main, STREAM).unwrap();
    timeout(Duration::from_secs(5), again.next())
        .await
        .expect("no frame after a new listener")
        .unwrap();
    assert!(rig.engine.spectrum_running());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_listeners_share_one_analyser() {
    let rig = rig(shelf(&[(1, 20.0)])).await;
    rig.sign_in().await;
    rig.play(&[track(1, 20.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    let mut first = rig.app.listen(Scope::Main, STREAM).unwrap();
    let mut second = rig.app.listen(Scope::Main, STREAM).unwrap();
    for listener in [&mut first, &mut second] {
        timeout(Duration::from_secs(5), listener.next())
            .await
            .expect("no frame came")
            .unwrap();
    }
    drop(first);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rig.engine.spectrum_running());
    timeout(Duration::from_secs(5), second.next())
        .await
        .expect("the second listener starved")
        .unwrap();
    drop(second);
    until("the analyser stops", || !rig.engine.spectrum_running()).await;
}
