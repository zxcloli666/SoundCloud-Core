use crate::common;

use common::{
    Rig, Script, encoded, get, loaded, open, paged, playlist_json, playlist_urn, quiet, rig,
    settle, track_json,
};
use serde_json::{Value, json};

const MINE: &str = "/me/playlists?limit=30&page=0";

fn with_art(mut value: Value, url: &str) -> Value {
    value["artwork_url"] = json!(url);
    value
}

fn carrying(mut playlist: Value, tracks: Vec<Value>) -> Value {
    playlist["tracks"] = json!(tracks);
    playlist
}

fn cover(rig: &Rig, id: i64) -> Value {
    get(&rig.app, &format!("playlist:{}", playlist_urn(id)))
        .map(|playlist| playlist["artwork_url"].clone())
        .unwrap_or(Value::Null)
}

fn track_asks(rig: &Rig, ids: &[i64]) -> usize {
    ids.iter()
        .map(|&id| rig.hits(&format!("/playlists/{}/tracks", encoded(&playlist_urn(id)))))
        .sum()
}

async fn mine(script: Script, count: usize) -> Rig {
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "my_playlists" })).await;
    loaded(&rig, "my_playlists", count).await;
    rig
}

async fn refresh_mine(rig: &Rig) {
    let before = rig.hits("/me/playlists");
    rig.call(
        "library.refresh",
        json!({ "key": { "list": "my_playlists" } }),
    )
    .await;
    settle("refreshed", || rig.hits("/me/playlists") > before).await;
    quiet(100).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn carried_tracks_give_the_cover_and_nothing_is_asked() {
    let carried = carrying(
        playlist_json(1),
        vec![track_json(5), with_art(track_json(6), "https://a/six.jpg")],
    );
    let own = carrying(
        with_art(playlist_json(2), "https://a/own.jpg"),
        vec![with_art(track_json(7), "https://a/seven.jpg")],
    );
    let rig = mine(
        Script::default().on(
            MINE,
            [paged(
                vec![carried, own, playlist_json(3)],
                false,
                Value::Null,
            )],
        ),
        3,
    )
    .await;
    assert_eq!(cover(&rig, 1), "https://a/six.jpg");
    assert_eq!(cover(&rig, 2), "https://a/own.jpg");
    quiet(200).await;
    assert_eq!(cover(&rig, 3), Value::Null);
    assert_eq!(track_asks(&rig, &[1, 2, 3]), 0);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_borrowed_cover_stays_until_real_artwork_arrives() {
    let carried = carrying(
        playlist_json(1),
        vec![with_art(track_json(5), "https://a/first.jpg")],
    );
    let rig = mine(
        Script::default().on(
            MINE,
            [
                paged(vec![carried], false, Value::Null),
                paged(vec![playlist_json(1)], false, Value::Null),
                paged(
                    vec![with_art(playlist_json(1), "https://a/own.jpg")],
                    false,
                    Value::Null,
                ),
            ],
        ),
        1,
    )
    .await;
    assert_eq!(cover(&rig, 1), "https://a/first.jpg");
    refresh_mine(&rig).await;
    assert_eq!(cover(&rig, 1), "https://a/first.jpg");
    refresh_mine(&rig).await;
    assert_eq!(cover(&rig, 1), "https://a/own.jpg");
    assert_eq!(track_asks(&rig, &[1]), 0);
}
