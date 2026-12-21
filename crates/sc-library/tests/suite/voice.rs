use crate::common;

use std::time::{Duration, Instant};

use common::{
    ME, Rig, Script, current, encoded, get, ok, page, paged, playlist_urn, rig, rig_with, settle,
    status, timing, track_json, urn,
};
use sc_library::Timing;
use serde_json::{Value, json};

const SLOW: Duration = Duration::from_secs(600);

fn wave(ids: &[i64]) -> String {
    let tracks: Vec<Value> = ids.iter().map(|id| track_json(*id)).collect();
    let ids: Vec<String> = ids.iter().map(ToString::to_string).collect();
    json!({ "clusters": [{ "id": "wave", "track_ids": ids, "tracks": tracks, "cursor": "w" }] })
        .to_string()
}

fn album(ids: &[i64]) -> String {
    let wanted = json!({ "state": "done", "availability": "wanted" });
    let tracks: Vec<Value> = ids
        .iter()
        .map(|id| {
            let mut track = track_json(*id);
            if *id == ids[0] {
                track["enrichment"] = wanted.clone();
            }
            track
        })
        .collect();
    json!({ "id": "al1", "title": "album", "tracks": tracks }).to_string()
}

fn history() -> String {
    let entry = json!({
        "id": "h1",
        "trackUrn": urn(31),
        "title": "heard",
        "artistName": "someone",
        "duration": 180000,
        "playedAt": "2026-12-01T10:00:00Z",
    });
    json!({ "collection": [entry], "total": 1 }).to_string()
}

async fn plays(rig: &Rig, key: Value, first: i64) {
    let started = rig.call("library.play", json!({ "key": key })).await;
    assert_eq!(started, true, "{key}");
    assert_eq!(current(&rig.player), Some(first), "{key}");
}

#[tokio::test]
async fn a_list_nobody_opened_plays_from_its_first_page() {
    let script = Script::default()
        .on("/artists/a1/tracks", [page([11, 12], false)])
        .on("/albums/al1", [ok(&album(&[21, 22, 23]))])
        .on(
            &format!("/playlists/{}/tracks", encoded(&playlist_urn(5))),
            [page([41, 42], false)],
        )
        .on(
            &format!("/tracks/{}", encoded(&urn(51))),
            [ok(&track_json(51).to_string())],
        )
        .on(
            &format!("/recommendations/similar/{}", encoded(&urn(61))),
            [ok(&wave(&[62, 63]))],
        )
        .on("/recommendations", [ok(&wave(&[71, 72]))])
        .on("/history", [ok(&history())]);
    let rig = rig(script).await;
    rig.sign_in().await;
    let artist =
        json!({ "list": "artist_tracks", "id": "a1", "role": "primary", "sort": "popular" });
    plays(&rig, artist.clone(), 11).await;
    plays(&rig, json!({ "list": "album", "id": "al1" }), 22).await;
    let playlist = json!({ "list": "playlist_tracks", "urn": playlist_urn(5) });
    plays(&rig, playlist, 41).await;
    plays(&rig, json!({ "list": "track", "urn": urn(51) }), 51).await;
    plays(&rig, json!({ "list": "similar_wave", "urn": urn(61) }), 62).await;
    plays(&rig, json!({ "list": "home_wave" }), 71).await;
    plays(&rig, json!({ "list": "history" }), 31).await;
    assert_eq!(rig.player.queue().context, None);
    assert_eq!(rig.hits("/artists/a1/tracks"), 1);
    plays(&rig, artist, 11).await;
    assert_eq!(rig.hits("/artists/a1/tracks"), 1);
}

#[tokio::test]
async fn a_start_and_a_shuffle_work_on_a_list_that_was_never_opened() {
    let script = Script::default().on("/artists/a1/tracks", [page(11..=15, false)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    let key = json!({ "list": "artist_tracks", "id": "a1", "role": "primary", "sort": "popular" });
    let start = json!({ "key": key, "start": urn(14) });
    assert_eq!(rig.call("library.play", start).await, true);
    assert_eq!(current(&rig.player), Some(14));
    let shuffled = json!({ "key": key, "shuffle": true });
    assert_eq!(rig.call("library.play", shuffled).await, true);
    assert!(rig.player.queue().shuffle);
}

#[tokio::test]
async fn a_first_page_that_never_comes_answers_false_within_the_bound() {
    let slow = Timing {
        play_wait: Duration::from_millis(400),
        ..timing()
    };
    let script = Script::default()
        .on("/artists/slow/tracks", [ok("{}").after(SLOW)])
        .on("/artists/gone/tracks", [status(404, "not_found")])
        .on("/albums/empty", [ok(&album(&[]))]);
    let rig = rig_with(script, slow, |_| {}).await;
    rig.sign_in().await;
    let artist = |id: &str| json!({ "list": "artist_tracks", "id": id, "role": "primary", "sort": "popular" });
    let begun = Instant::now();
    let answer = rig
        .call("library.play", json!({ "key": artist("slow") }))
        .await;
    assert_eq!(answer, false);
    assert!(begun.elapsed() < Duration::from_secs(10));
    let answer = rig
        .call("library.play", json!({ "key": artist("gone") }))
        .await;
    assert_eq!(answer, false);
    let empty = json!({ "list": "album", "id": "empty" });
    assert_eq!(
        rig.call("library.play", json!({ "key": empty })).await,
        false
    );
    assert_eq!(current(&rig.player), None);
}

fn users(ids: &[i64]) -> Vec<Value> {
    ids.iter()
        .map(|id| json!({ "id": id, "urn": format!("soundcloud:users:{id}"), "username": format!("user {id}") }))
        .collect()
}

fn cursor(ids: &[i64], next: bool) -> String {
    let tracks: Vec<Value> = ids.iter().map(|id| track_json(*id)).collect();
    let mut body = json!({ "collection": tracks });
    if next {
        body["next_href"] = json!("?limit=50&offset=50");
    }
    body.to_string()
}

fn gets(rig: &Rig, path: &str) -> usize {
    rig.server
        .hits()
        .iter()
        .filter(|hit| hit.method == "GET" && hit.path.split('?').next() == Some(path))
        .count()
}

#[tokio::test]
async fn superlikes_and_followings_are_walked_whole_and_cached_until_something_changes() {
    let superlike = format!("POST /superlikes/{}", encoded(&urn(9)));
    let script = Script::default()
        .on(
            "/superlikes",
            [ok(&cursor(&[1, 2], true)), ok(&cursor(&[2, 3], false))],
        )
        .on(&superlike, [ok(r#"{"used":1,"limit":10}"#)])
        .on(
            "/me/followings?limit=200&page=0",
            [paged(users(&[1, 2]), true, Value::Null)],
        )
        .on(
            "/me/followings?limit=200&page=1",
            [paged(users(&[2, 3]), false, Value::Null)],
        );
    let rig = rig(script).await;
    rig.sign_in().await;
    let ids = |tracks: Vec<sc_model::Track>| tracks.into_iter().map(|t| t.id).collect::<Vec<_>>();
    assert_eq!(ids(rig.library.all_superlikes().await.unwrap()), [1, 2, 3]);
    assert_eq!(gets(&rig, "/superlikes"), 2);
    assert_eq!(ids(rig.library.all_superlikes().await.unwrap()), [1, 2, 3]);
    assert_eq!(gets(&rig, "/superlikes"), 2);
    let named = |users: Vec<sc_model::User>| users.into_iter().map(|u| u.id).collect::<Vec<_>>();
    assert_eq!(
        named(rig.library.all_followings().await.unwrap()),
        [1, 2, 3]
    );
    assert_eq!(gets(&rig, "/me/followings"), 2);
    assert_eq!(
        named(rig.library.all_followings().await.unwrap()),
        [1, 2, 3]
    );
    assert_eq!(gets(&rig, "/me/followings"), 2);
    assert!(rig.library.superlike(&urn(9), true).await);
    rig.library.all_followings().await.unwrap();
    assert_eq!(gets(&rig, "/me/followings"), 4);
    rig.library.all_superlikes().await.unwrap();
    assert_eq!(gets(&rig, "/superlikes"), 3);
    rig.library.all_superlikes().await.unwrap();
    assert_eq!(gets(&rig, "/superlikes"), 3);
}

fn epoch(rig: &Rig) -> u64 {
    get(&rig.app, "library.owned").unwrap()["epoch"]
        .as_u64()
        .unwrap()
}

#[tokio::test]
async fn the_owned_signal_grows_once_per_change_and_resets_on_sign_out() {
    let user = "soundcloud:users:5";
    let script = Script::default()
        .on(
            &format!("POST /superlikes/{}", encoded(&urn(3))),
            [ok(r#"{"used":1,"limit":10}"#)],
        )
        .on(
            &format!("DELETE /likes/tracks/{}", encoded(&urn(4))),
            [status(403, "forbidden")],
        );
    let rig = rig(script).await;
    rig.sign_in().await;
    assert_eq!(epoch(&rig), 0);
    assert!(rig.library.like(&urn(1), true).await);
    assert_eq!(epoch(&rig), 1);
    assert!(rig.library.like(&urn(1), false).await);
    assert_eq!(epoch(&rig), 2);
    assert!(rig.library.superlike(&urn(3), true).await);
    assert_eq!(epoch(&rig), 3);
    assert!(rig.library.follow(user, true).await);
    assert_eq!(epoch(&rig), 4);
    assert!(!rig.library.like(&urn(4), false).await);
    assert_eq!(epoch(&rig), 4);
    rig.library.dislike(&urn(6)).await;
    assert_eq!(epoch(&rig), 4);
    rig.auth.logout().await;
    let app = rig.app.clone();
    settle("owned reset", move || {
        get(&app, "library.owned").is_some_and(|owned| owned["epoch"] == 0)
    })
    .await;
    assert!(get(&rig.app, &format!("user:{ME}")).is_none());
}
