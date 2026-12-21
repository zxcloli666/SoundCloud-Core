use crate::common;

use std::time::Duration;

use common::{Rig, Script, current, ok, page, rig, rig_with, timing, track, tracks};
use sc_library::Timing;
use serde_json::{Value, json};

const ALL_LIKES: &str = "/me/likes/tracks?limit=200&page=0";

fn artist(id: &str) -> Value {
    json!({ "list": "artist_tracks", "id": id, "role": "primary", "sort": "popular" })
}

fn album() -> String {
    let wanted = json!({ "state": "done", "availability": "wanted" });
    let mut first = common::track_json(21);
    first["enrichment"] = wanted;
    let rest = [22, 23].map(common::track_json);
    json!({ "id": "al1", "title": "album", "tracks": [first, rest[0], rest[1]] }).to_string()
}

fn order(rig: &Rig) -> Vec<i64> {
    rig.player.tracks().iter().map(|track| track.id).collect()
}

async fn queue(rig: &Rig, key: Value) -> Value {
    rig.call("library.queue", json!({ "key": key })).await
}

#[tokio::test]
async fn lists_nobody_opened_go_right_after_the_current_track() {
    let script = Script::default()
        .on("/artists/a1/tracks", [page([11, 12], false)])
        .on("/albums/al1", [ok(&album())])
        .on(ALL_LIKES, [page(31..=32, false)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    assert_eq!(queue(&rig, artist("a1")).await, true);
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(order(&rig), [1, 11, 12, 2]);
    assert_eq!(
        queue(&rig, json!({ "list": "album", "id": "al1" })).await,
        true
    );
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(order(&rig), [1, 11, 12, 22, 23, 2]);
    assert_eq!(queue(&rig, json!({ "list": "likes" })).await, true);
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(order(&rig), [1, 11, 12, 22, 23, 31, 32, 2]);
}

#[tokio::test]
async fn with_nothing_playing_the_queue_starts_the_first_track() {
    let rig = rig(Script::default().on("/artists/a1/tracks", [page([11, 12], false)])).await;
    rig.sign_in().await;
    assert_eq!(queue(&rig, artist("a1")).await, true);
    assert_eq!(current(&rig.player), Some(11));
    assert_eq!(order(&rig), [11, 12]);
}

#[tokio::test]
async fn a_first_page_that_never_comes_queues_nothing() {
    let slow = Timing {
        play_wait: Duration::from_millis(400),
        ..timing()
    };
    let script = Script::default().on(
        "/artists/slow/tracks",
        [ok("{}").after(Duration::from_secs(600))],
    );
    let rig = rig_with(script, slow, |_| {}).await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    assert_eq!(queue(&rig, artist("slow")).await, false);
    assert_eq!(order(&rig), [1, 2]);
}

#[tokio::test]
async fn a_first_page_that_never_comes_starts_nothing() {
    let slow = Timing {
        play_wait: Duration::from_millis(400),
        ..timing()
    };
    let script = Script::default().on(
        "/artists/slow/tracks",
        [ok("{}").after(Duration::from_secs(600))],
    );
    let rig = rig_with(script, slow, |_| {}).await;
    rig.sign_in().await;
    assert_eq!(queue(&rig, artist("slow")).await, false);
    assert_eq!(current(&rig.player), None);
}
