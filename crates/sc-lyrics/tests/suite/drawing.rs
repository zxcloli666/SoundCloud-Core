use crate::common;

use std::time::Duration;

use common::*;
use sc_app::Change;
use sc_lyrics::{ACTIVE_KEY, FAMILY};
use serde_json::json;
use tokio::sync::broadcast::Receiver;

fn count_lyrics_writes(bus: &mut Receiver<Change>) -> usize {
    let mut count = 0;
    while let Ok(change) = bus.try_recv() {
        if let Change::Slice(slice) = change
            && (slice.key.as_ref() == ACTIVE_KEY || slice.key.starts_with(FAMILY))
        {
            count += 1;
        }
    }
    count
}

#[tokio::test]
async fn lyrics_sleeps_while_not_drawing_and_catches_up_on_show() {
    let script = Script::default().on(&lyrics_path(1), [found(SONG)]);
    let (_dir, rig) = rig(script).await;
    rig.sign_in().await;
    rig.call("lyrics.follow", json!({ "on": true })).await;

    rig.app.set_surface("app", false);
    rig.until("surface hidden", || !rig.app.drawing()).await;

    let mut bus = rig.app.store().bus().subscribe();
    rig.play(1);
    rig.player.resume();
    rig.at(11.0, true);
    tokio::time::sleep(Duration::from_millis(120)).await;

    assert_eq!(rig.server.count(&lyrics_path(1)), 0);
    assert_eq!(count_lyrics_writes(&mut bus), 0);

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
    rig.until("surface hidden", || !rig.app.drawing()).await;

    let mut bus = rig.app.store().bus().subscribe();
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

    assert_eq!(count_lyrics_writes(&mut bus), 0);
}
