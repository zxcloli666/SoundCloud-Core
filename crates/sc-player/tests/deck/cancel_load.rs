use std::sync::Arc;

use serde_json::json;
use tokio::sync::Semaphore;

use crate::rig::{Rig, rig, shelf, track, until, urn};

fn playing(rig: &Rig) -> bool {
    rig.slice("player.now")["playing"] == true
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_cancelled_load_pauses_and_play_loads_the_track_again() {
    let gate = Arc::new(Semaphore::new(0));
    let mut stock = shelf(&[(1, 2.0), (2, 2.0)]);
    stock.audio_gate = Some(gate.clone());
    let rig = rig(stock).await;
    rig.play(&[track(1, 2.0), track(2, 2.0)]);
    until("track 1 downloads", || {
        !rig.server.hits("GET", "/audio/1").is_empty()
    })
    .await;
    assert_eq!(rig.deck()["loading"], true);

    rig.app
        .dispatch("player.cancel_load", json!(null))
        .await
        .unwrap();
    until("the load is dropped", || rig.deck()["loading"] == false).await;
    until("the player pauses", || !playing(&rig)).await;
    assert_eq!(rig.deck()["file"], urn(1));
    assert_eq!(rig.current(), Some(1));

    gate.add_permits(8);
    until("the dropped download still lands in the cache", || {
        rig.cache.get_cache_entry(&urn(1)).is_some()
    })
    .await;
    assert!(!rig.engine.has_track());
    assert!(!playing(&rig));
    assert_eq!(rig.deck()["loading"], false);

    rig.player.resume();
    until("track 1 plays from the cache", || rig.playing_file(1)).await;
    assert!(playing(&rig));
    assert_eq!(rig.server.hits("GET", "/audio/1").len(), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cancel_load_leaves_a_playing_track_alone() {
    let rig = rig(shelf(&[(1, 4.0)])).await;
    rig.play(&[track(1, 4.0)]);
    until("track 1 plays", || rig.playing_file(1)).await;

    rig.app
        .dispatch("player.cancel_load", json!(null))
        .await
        .unwrap();
    assert!(playing(&rig));
    assert!(rig.playing_file(1));
    assert!(rig.engine.has_track());
}
