use std::sync::Arc;

use serde_json::json;
use tokio::sync::Semaphore;

use crate::rig::{rig, shelf, track, until};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_started_track_takes_fresh_metadata_and_its_full_duration() {
    let mut stock = shelf(&[(1, 8.0)]);
    stock.fresh.insert(
        1,
        json!({
            "title": "fresh one",
            "artwork_url": "https://i1.sndcdn.com/fresh.jpg",
            "permalink_url": "https://soundcloud.com/artist/one",
            "duration": 30_000,
            "user": { "username": "renamed" },
        }),
    );
    let gate = Arc::new(Semaphore::new(0));
    stock.fresh_gate = Some(gate.clone());
    stock.resolved = Some(json!({ "kind": "track", "full_duration": 8_500, "duration": 30_000 }));
    let rig = rig(stock).await;
    rig.play(&[track(1, 30.0)]);

    until("track 1 plays", || rig.playing_file(1)).await;
    assert_eq!(rig.player.current().unwrap().title, "track 1");
    let engine = rig.deck()["duration"].as_f64().unwrap();
    assert!((engine - 8.0).abs() < 0.05, "{engine}");
    gate.add_permits(1);
    until("the fresh metadata lands", || {
        rig.player
            .current()
            .is_some_and(|track| track.title == "fresh one")
    })
    .await;
    let now = rig.player.current().unwrap();
    assert_eq!(
        now.artwork_url.as_deref(),
        Some("https://i1.sndcdn.com/fresh.jpg")
    );
    assert_eq!(now.user.username, "renamed");
    assert_eq!(now.user.urn, "soundcloud:users:1");
    assert_eq!(now.duration, 8_500);
    until("the deck takes the full duration", || {
        rig.deck()["duration"] == 8.5
    })
    .await;
    let resolved = rig.server.hits("GET", "/resolve");
    assert_eq!(resolved.len(), 1);
    assert!(resolved[0].path.contains("soundcloud.com%2Fartist%2Fone"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_track_without_fresh_metadata_plays_as_it_was() {
    let rig = rig(shelf(&[(1, 2.0)])).await;
    rig.play(&[track(1, 2.0)]);

    until("track 1 plays", || rig.playing_file(1)).await;
    until("the metadata was asked", || {
        rig.server
            .hits("GET", "/tracks/soundcloud%3Atracks%3A1")
            .len()
            == 1
    })
    .await;
    assert_eq!(rig.player.current().unwrap().title, "track 1");
    assert!(rig.server.hits("GET", "/resolve").is_empty());
}
