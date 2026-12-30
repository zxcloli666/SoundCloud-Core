use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

use crate::rig::{rig, shelf, track, until, urn};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn track_trim_starts_at_start_ms_and_advances_at_end_ms() {
    let rig = rig(shelf(&[(1, 6.0), (2, 3.0)])).await;
    rig.sign_in().await;

    let set = rig
        .app
        .dispatch(
            "player.set_trim",
            json!({ "urn": urn(1), "start_ms": 2000, "end_ms": 3200 }),
        )
        .await
        .unwrap();
    assert_eq!(set, json!({ "start_ms": 2000, "end_ms": 3200 }));

    rig.play(&[track(1, 6.0), track(2, 3.0)]);
    until("track 1 plays past trim start", || {
        rig.playing_file(1) && rig.engine.position() >= 1.9
    })
    .await;

    until("track 2 starts after trim end_ms", || {
        rig.current() == Some(2)
    })
    .await;
    assert!(
        rig.engine.position() < 5.0,
        "should have advanced before natural end"
    );

    rig.app
        .dispatch("player.clear_trim", json!({ "urn": urn(1) }))
        .await
        .unwrap();
    assert_eq!(rig.slice("settings.core")["track_trims"], json!({}));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn track_trim_is_bypassed_inside_together_room() {
    let rig = rig(shelf(&[(1, 5.0), (2, 3.0)])).await;
    rig.sign_in().await;

    rig.app
        .dispatch(
            "player.set_trim",
            json!({ "urn": urn(1), "start_ms": 2500, "end_ms": 3200 }),
        )
        .await
        .unwrap();

    rig.player
        .set_start_gate(Some(Arc::new(|_urn| Box::pin(async { Some(0.0) }))));
    rig.play(&[track(1, 5.0), track(2, 3.0)]);

    until("track 1 plays in room", || rig.playing_file(1)).await;
    assert!(
        rig.engine.position() < 1.5,
        "trim start must be bypassed in room, got {}",
        rig.engine.position()
    );
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(rig.current(), Some(1));
    rig.player.set_start_gate(None);
}
