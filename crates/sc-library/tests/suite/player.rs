use crate::common;

use std::fs;
use std::time::Duration;

use common::{
    LIKES_FIRST, Rig, Script, deck_rig, encoded, get, keys, ok, page, paged, quiet, rig, rig_with,
    settle, timing, track, track_json, tracks, urn,
};
use sc_app::Change;
use sc_library::{ListKey, TrackEntity};
use sc_player::QUEUE_KEY;
use serde_json::{Value, json};
use tokio::sync::broadcast::Receiver;

const RESOLVED: &str = r#"{"kind":"track","full_duration":200000,"duration":30000}"#;
const ALL_LIKES: &str = "/me/likes/tracks?limit=200&page=0";

fn family(ids: &[i64]) -> Vec<String> {
    let mut keys: Vec<String> = ids.iter().map(|id| format!("track:{}", urn(*id))).collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn the_track_family_follows_the_queue() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    let app = rig.app.clone();
    settle("queued", move || keys(&app, "track:") == family(&[1, 2, 3])).await;
    rig.player.remove(2);
    let app = rig.app.clone();
    settle("removed", move || keys(&app, "track:") == family(&[1, 2])).await;
    rig.player.set_queue(tracks([4]));
    let app = rig.app.clone();
    settle("replaced", move || keys(&app, "track:") == family(&[1, 4])).await;
    let mut renamed = track(4);
    renamed.title = "renamed".into();
    rig.player.replace_track(renamed);
    let app = rig.app.clone();
    let key = format!("track:{}", urn(4));
    settle("renamed", move || {
        get(&app, &key).unwrap()["title"] == "renamed"
    })
    .await;
    rig.player.clear();
    let app = rig.app.clone();
    settle("cleared", move || keys(&app, "track:") == family(&[1])).await;
    rig.player.undo_clear();
    let app = rig.app.clone();
    settle("restored", move || keys(&app, "track:") == family(&[1, 4])).await;
}

#[tokio::test]
async fn a_fresh_server_copy_reaches_the_player_and_a_listed_track_outlives_the_queue() {
    let mut fresh = track_json(1);
    fresh["title"] = json!("fresh");
    let user = "soundcloud:users:1";
    let rig = rig(Script::default().on(
        &format!("/users/{}/tracks", encoded(user)),
        [paged(vec![fresh], false, Value::Null)],
    ))
    .await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    let list = rig.library.open(ListKey::UserTracks { urn: user.into() });
    let player = rig.player.clone();
    settle("player copy", move || {
        player
            .tracks()
            .first()
            .is_some_and(|track| track.title == "fresh")
    })
    .await;
    assert!(get(&rig.app, &list).is_some());
    rig.player.set_queue(tracks([3]));
    rig.player.play(track(3), None, None);
    let app = rig.app.clone();
    settle("queue left", move || {
        keys(&app, "track:") == family(&[1, 3])
    })
    .await;
    assert_eq!(
        get(&rig.app, &format!("track:{}", urn(1))).unwrap()["title"],
        "fresh"
    );
}

#[tokio::test]
async fn the_old_blocklist_is_imported_and_hides_tracks_at_start() {
    let old = r#"{"state":{"owner":"soundcloud:users:7","entries":[
        {"kind":"user","id":"2","name":"artist 2","avatar_url":null,"sc_user_ids":[]}
    ]},"version":1}"#;
    let rig = rig_with(
        Script::default().on("/blocked-artists", [page([], false)]),
        timing(),
        |data| {
            fs::create_dir_all(data).unwrap();
            fs::write(data.join("sc-blocked-artists.json"), old).unwrap();
        },
    )
    .await;
    let blocked = get(&rig.app, "library.blocked").unwrap();
    assert_eq!(blocked[0]["id"], "2");
    assert_eq!(blocked[0]["sc_user_ids"], json!([]));
    assert!(rig.library.hides(&track(2)));
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player.next();
    assert_eq!(common::current(&rig.player), Some(3));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_decks_fresh_copy_reaches_the_entity_once_and_does_not_come_back() {
    let mut relisted = preview_json(1);
    relisted["title"] = json!("fresh one");
    let fresh =
        json!({ "title": "fresh one", "duration": 30_000, "user": { "username": "renamed" } });
    let rig = deck_rig(
        Script::default()
            .on(
                LIKES_FIRST,
                [
                    paged(vec![preview_json(1)], false, Value::Null),
                    paged(vec![relisted], false, Value::Null),
                ],
            )
            .on(&metadata(1), [ok(&fresh.to_string()).after(SLOW)])
            .on("/resolve", [ok(RESOLVED)]),
    )
    .await;
    rig.sign_in().await;
    rig.library.open(ListKey::Likes);
    settle("likes", || rig.items("likes") == [urn(1)]).await;
    assert!(rig.library.play(&ListKey::Likes, None, false).await);
    let mut bus = rig.app.store().bus().subscribe();
    settle("the fresh copy in the family", || {
        rig.track(&urn(1))["duration"] == 200_000
    })
    .await;
    quiet(150).await;
    let changed = published(&mut bus);
    let entity = format!("track:{}", urn(1));
    assert_eq!(times(&changed, &entity), 1);
    assert_eq!(times(&changed, QUEUE_KEY), 1);
    let now = rig.player.current().unwrap();
    assert_eq!(now.title, "fresh one");
    assert_eq!(now.duration, 200_000);
    assert_eq!(now.genre.as_deref(), Some("house"));
    assert_eq!(now.user.username, "renamed");
    assert_eq!(
        serde_json::to_value(TrackEntity::from_track((*now).clone())).unwrap(),
        rig.track(&urn(1))
    );
    assert_eq!(rig.items("likes"), vec![urn(1)]);
    rig.library.refresh(&ListKey::Likes);
    settle("the preview copy landed", || {
        rig.track(&urn(1))["user"]["username"] == "artist 1"
    })
    .await;
    settle("the player took it", || {
        rig.player
            .current()
            .is_some_and(|track| track.user.username == "artist 1")
    })
    .await;
    assert_eq!(rig.track(&urn(1))["duration"], 200_000);
    assert_eq!(rig.player.current().unwrap().duration, 200_000);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_newer_copy_that_lands_while_the_deck_asks_is_kept() {
    let mut newer = track_json(1);
    newer["playback_count"] = json!(999);
    let fresh = json!({ "genre": "fresh genre", "description": "fresh words" });
    let artist = "soundcloud:users:1";
    let rig = deck_rig(
        Script::default()
            .on(&metadata(1), [ok(&fresh.to_string()).after(SLOW)])
            .on(
                &format!("/users/{}/tracks", encoded(artist)),
                [paged(vec![newer], false, Value::Null)],
            ),
    )
    .await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks([1])), None);
    settle("the library holds it", || rig.track(&urn(1)).is_object()).await;
    rig.library.open(ListKey::UserTracks { urn: artist.into() });
    settle("the newer copy reached the player", || {
        played(&rig)["playback_count"] == 999
    })
    .await;
    settle("the fresh copy landed", || {
        played(&rig)["genre"] == "fresh genre"
    })
    .await;
    quiet(100).await;
    for copy in [played(&rig), rig.track(&urn(1))] {
        assert_eq!(copy["playback_count"], 999);
        assert_eq!(copy["genre"], "fresh genre");
        assert_eq!(copy["description"], "fresh words");
    }
}

#[tokio::test]
async fn a_shuffle_from_likes_takes_the_librarys_liked_snapshot() {
    let synced = json!({ "status": "ready", "lastCompletedAt": "2026-11-01T00:00:00Z" });
    let all: Vec<Value> = (1..=3).map(track_json).collect();
    let rig = rig(Script::default()
        .on(ALL_LIKES, [paged(all, false, synced)])
        .on(LIKES_FIRST, [page([1, 2], true)]))
    .await;
    rig.sign_in().await;
    assert!(rig.library.all_liked().await.unwrap().complete);
    rig.library.open(ListKey::Likes);
    settle("likes", || rig.items("likes") == [urn(1), urn(2)]).await;
    assert!(rig.library.play(&ListKey::Likes, None, true).await);
    settle("the rest queued", || rig.player.tracks().len() == 3).await;
    let sweeps = rig
        .server
        .hits()
        .iter()
        .filter(|hit| hit.path == ALL_LIKES)
        .count();
    assert_eq!(sweeps, 1);
}

const SLOW: Duration = Duration::from_millis(400);

fn metadata(id: i64) -> String {
    format!("GET /tracks/{}", encoded(&urn(id)))
}

fn preview_json(id: i64) -> Value {
    let mut track = track_json(id);
    track["duration"] = json!(30_000);
    track["permalink_url"] = json!(format!("https://soundcloud.com/artist-{id}/one"));
    track["genre"] = json!("house");
    track
}

fn played(rig: &Rig) -> Value {
    serde_json::to_value(&*rig.player.current().unwrap()).unwrap()
}

fn published(bus: &mut Receiver<Change>) -> Vec<String> {
    std::iter::from_fn(|| bus.try_recv().ok())
        .filter_map(|change| match change {
            Change::Slice(slice) => Some(slice.key.to_string()),
            Change::Event(_) => None,
        })
        .collect()
}

fn times(changed: &[String], key: &str) -> usize {
    changed.iter().filter(|known| *known == key).count()
}
