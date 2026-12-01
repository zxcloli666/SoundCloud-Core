mod common;

use common::*;
use serde_json::{Value, json};

fn comments_path(id: i64) -> String {
    format!("/tracks/{}/comments?limit=50&page=0", encoded(&urn(id)))
}

fn timeline(rig: &Rig) -> Value {
    rig.get("lyrics.comments").unwrap()
}

fn comment_urn(id: i64) -> String {
    format!("soundcloud:comments:{id}")
}

async fn ready(rig: &Rig) {
    rig.sign_in().await;
    rig.call("lyrics.follow_comments", json!({ "on": true }))
        .await;
    rig.play(1);
    rig.until("the timeline has the timed comments", || {
        timeline(rig)["items"]
            .as_array()
            .is_some_and(|items| items.len() == 3)
    })
    .await;
}

fn script() -> Script {
    Script::default().on(
        &comments_path(1),
        [comments_page(vec![
            comment(1, Some(20000), "b"),
            comment(2, Some(10000), "a"),
            comment(3, None, "untimed"),
            comment(4, Some(30000), "   "),
            comment(5, Some(20500), "c"),
        ])],
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_timeline_is_sorted_and_the_window_follows_the_position() {
    let (rig, _dir) = rig(script()).await;
    ready(&rig).await;
    assert_eq!(timeline(&rig)["track"], urn(1));
    assert_eq!(
        timeline(&rig)["items"],
        json!([comment_urn(2), comment_urn(1), comment_urn(5)])
    );
    rig.at(0.0, false);
    rig.until("nothing yet", || {
        timeline(&rig)["shown"].is_null() && timeline(&rig)["active"].is_null()
    })
    .await;
    rig.at(9.0, false);
    rig.until("the first comment is coming", || {
        timeline(&rig)["shown"] == json!({ "from": 0, "to": 1 })
    })
    .await;
    assert!(timeline(&rig)["active"].is_null());
    rig.at(10.5, false);
    rig.until("the first comment is active", || {
        timeline(&rig)["active"] == json!(0)
    })
    .await;
    rig.at(19.0, false);
    rig.until("the window moved to the pair", || {
        timeline(&rig)["shown"] == json!({ "from": 1, "to": 3 })
    })
    .await;
    assert_eq!(timeline(&rig)["active"], json!(0));
    rig.at(25.0, false);
    rig.until("the window is empty", || timeline(&rig)["shown"].is_null())
        .await;
    assert_eq!(timeline(&rig)["active"], json!(2));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_window_slides_by_itself_while_the_clock_runs() {
    let (rig, _dir) = rig(script()).await;
    ready(&rig).await;
    rig.player.set_rate(2.0);
    rig.at(8.9, true);
    rig.until("the window opens", || {
        timeline(&rig)["shown"] == json!({ "from": 0, "to": 1 })
    })
    .await;
    rig.until("the comment is active", || {
        timeline(&rig)["active"] == json!(0)
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn floating_comments_off_hides_the_window_and_unfollow_clears_the_timeline() {
    let (rig, _dir) = rig(script()).await;
    ready(&rig).await;
    rig.at(10.5, false);
    rig.until("shown", || !timeline(&rig)["shown"].is_null())
        .await;
    rig.call("settings.patch", json!({ "floatingComments": false }))
        .await;
    rig.until("hidden", || timeline(&rig)["shown"].is_null())
        .await;
    assert_eq!(timeline(&rig)["active"], json!(0));
    rig.call("lyrics.follow_comments", json!({ "on": false }))
        .await;
    rig.until("cleared", || timeline(&rig)["track"].is_null())
        .await;
    assert_eq!(timeline(&rig)["items"], json!([]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_timeline_uses_the_library_list_once_and_moves_with_the_track() {
    let (rig, _dir) = rig(script()).await;
    ready(&rig).await;
    let before = rig
        .server
        .count(&format!("/tracks/{}/comments", encoded(&urn(1))));
    assert_eq!(before, 1);
    rig.play(2);
    rig.until("the timeline moved to the next track", || {
        timeline(&rig)["track"] == json!(urn(2))
    })
    .await;
}
