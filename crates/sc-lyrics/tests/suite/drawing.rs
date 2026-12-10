use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::*;
use sc_app::Change;
use sc_lyrics::{ACTIVE_KEY, FAMILY};
use serde_json::json;

fn count_lyrics_writes(rig: &Rig) -> (Arc<AtomicUsize>, tokio::task::JoinHandle<()>) {
    let mut rx = rig.app.store().bus().subscribe();
    let count = Arc::new(AtomicUsize::new(0));
    let out = count.clone();
    let task = tokio::spawn(async move {
        while let Ok(change) = rx.recv().await {
            if let Change::Slice(slice) = change
                && (slice.key.as_ref() == ACTIVE_KEY || slice.key.starts_with(FAMILY))
            {
                count.fetch_add(1, Ordering::SeqCst);
            }
        }
    });
    (out, task)
}

#[tokio::test]
async fn lyrics_sleeps_while_not_drawing_and_catches_up_on_show() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.follow", json!({ "on": true })).await;

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!rig.app.drawing());

    let (writes, task) = count_lyrics_writes(&rig);
    rig.play(1);
    rig.player.resume();
    rig.at(11.0, true);
    tokio::time::sleep(Duration::from_millis(200)).await;

    assert_eq!(rig.server.count(&lyrics_path(1)), 0);
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    task.abort();

    rig.app.set_surface("app", true);
    rig.until("active line catches up on show", || {
        rig.active()["track"] == json!(urn(1)) && rig.active()["line"].as_u64().is_some()
    })
    .await;
    assert_eq!(rig.server.count(&lyrics_path(1)), 1);
}

#[tokio::test]
async fn discord_line_updates_while_not_drawing_without_slice_writes() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;

    rig.app.set_surface("app", false);
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert!(!rig.app.drawing());

    let (writes, task) = count_lyrics_writes(&rig);
    rig.lyrics.set_discord(true);
    let mut line = rig.lyrics.discord_line();

    rig.play(1);
    rig.player.resume();
    rig.at(11.0, false);
    tokio::time::timeout(
        Duration::from_secs(10),
        line.wait_for(|text| text.as_deref() == Some("first")),
    )
    .await
    .expect("first discord line")
    .unwrap();

    rig.at(21.0, false);
    tokio::time::timeout(
        Duration::from_secs(10),
        line.wait_for(|text| text.as_deref() == Some("second")),
    )
    .await
    .expect("second discord line")
    .unwrap();

    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(writes.load(Ordering::SeqCst), 0);
    task.abort();
}
