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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn dropping_a_hover_during_decoder_start_resumes_the_main_track() {
    let rig = rig(shelf(&[(1, 30.0), (2, 8.0)])).await;
    rig.sign_in().await;
    rig.settings(json!({"hover_preview_during_playback":true}))
        .await;
    rig.cache
        .ensure(
            &urn(2),
            &sc_cache::Ask::default(),
            sc_cache::Priority::Playback,
        )
        .await
        .unwrap();
    rig.play(&[crate::rig::track(1, 30.0)]);
    until("main started", || rig.playing_file(1)).await;
    let mut play = Box::pin(
        rig.app
            .dispatch("preview.play", json!({"urn":urn(2),"kind":"hover"})),
    );
    std::future::poll_fn(|cx| {
        assert!(play.as_mut().poll(cx).is_pending());
        if rig.player.now().playing {
            std::task::Poll::Pending
        } else {
            std::task::Poll::Ready(())
        }
    })
    .await;
    drop(play);
    until("main resumed", || rig.player.now().playing).await;
    assert_eq!(phase(&rig), "idle");
    assert!(rig.engine.preview().position_ms().is_none());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ending_hover_does_not_invalidate_an_incoming_moment() {
    let rig = rig(shelf(&[(1, 8.0), (2, 8.0)])).await;
    rig.sign_in().await;
    rig.app
        .dispatch(
            "preview.play",
            json!({"urn":urn(1),"kind":"hover","end_ms":1200}),
        )
        .await
        .unwrap();
    let gate = Arc::new(Semaphore::new(0));
    rig.shelf.lock().unwrap().audio_gate = Some(gate.clone());
    let app = rig.app.clone();
    let moment = tokio::spawn(async move {
        app.dispatch("preview.play", json!({"urn":urn(2),"kind":"moment"}))
            .await
    });
    until("incoming moment", || {
        !rig.server.hits("GET", "/audio/2").is_empty()
    })
    .await;
    until("hover ended", || phase(&rig) == "idle").await;
    gate.add_permits(4);
    moment.await.unwrap().unwrap();
    assert_eq!(rig.slice("player.preview")["kind"], "moment");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resuming_the_main_track_cancels_the_moment_replacing_a_hover() {
    let rig = rig(shelf(&[(1, 30.0), (2, 8.0), (3, 8.0)])).await;
    rig.sign_in().await;
    rig.settings(json!({"hover_preview_during_playback":true}))
        .await;
    rig.play(&[crate::rig::track(1, 30.0)]);
    until("main started", || rig.playing_file(1)).await;
    rig.app
        .dispatch("preview.play", json!({"urn":urn(2),"kind":"hover"}))
        .await
        .unwrap();
    assert!(!rig.player.now().playing);
    let gate = Arc::new(Semaphore::new(0));
    rig.shelf.lock().unwrap().audio_gate = Some(gate.clone());
    let app = rig.app.clone();
    let moment = tokio::spawn(async move {
        app.dispatch("preview.play", json!({"urn":urn(3),"kind":"moment"}))
            .await
    });
    until("moment requested", || {
        !rig.server.hits("GET", "/audio/3").is_empty()
    })
    .await;
    rig.player.resume();
    until("hover stopped", || phase(&rig) == "idle").await;
    gate.add_permits(4);
    let error = moment.await.unwrap().unwrap_err();
    assert_eq!(error.code, "preview_superseded");
    assert!(rig.player.now().playing);
    assert!(rig.engine.preview().position_ms().is_none());
}
