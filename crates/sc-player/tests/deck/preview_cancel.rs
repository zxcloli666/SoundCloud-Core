use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::rig::{Rig, rig, shelf, until, urn};

fn phase(rig: &Rig) -> Value {
    rig.slice("player.preview")["phase"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_with_kind_cancels_an_in_flight_load_of_that_kind() {
    let gate = Arc::new(Semaphore::new(0));
    let mut tracks = shelf(&[(2, 8.0)]);
    tracks.audio_gate = Some(gate.clone());
    let rig = rig(tracks).await;
    rig.sign_in().await;

    let app = rig.app.clone();
    let playing = tokio::spawn(async move {
        app.dispatch(
            "preview.play",
            json!({ "urn": urn(2), "kind": "moment", "start_ms": 1000 }),
        )
        .await
    });

    until("audio fetch in flight", || {
        !rig.server.hits("GET", "/audio/2").is_empty()
    })
    .await;

    rig.app
        .dispatch("preview.stop", json!({ "fade_ms": 0, "kind": "moment" }))
        .await
        .unwrap();
    gate.add_permits(4);

    let err = playing.await.unwrap().unwrap_err();
    assert_eq!(err.code, "preview_superseded");
    assert_eq!(phase(&rig), "idle");
    assert!(rig.engine.preview().position_ms().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stop_of_another_kind_does_not_cancel_an_in_flight_load() {
    let gate = Arc::new(Semaphore::new(0));
    let mut tracks = shelf(&[(2, 8.0)]);
    tracks.audio_gate = Some(gate.clone());
    let rig = rig(tracks).await;
    rig.sign_in().await;

    let app = rig.app.clone();
    let playing = tokio::spawn(async move {
        app.dispatch(
            "preview.play",
            json!({ "urn": urn(2), "kind": "moment", "start_ms": 1000 }),
        )
        .await
    });

    until("audio fetch in flight", || {
        !rig.server.hits("GET", "/audio/2").is_empty()
    })
    .await;

    rig.app
        .dispatch("preview.stop", json!({ "fade_ms": 0, "kind": "hover" }))
        .await
        .unwrap();
    gate.add_permits(4);

    let started = playing.await.unwrap().unwrap();
    assert_eq!(started["start_ms"], 1000);
    assert_eq!(phase(&rig), "playing");
    assert_eq!(rig.slice("player.preview")["kind"], "moment");
}
