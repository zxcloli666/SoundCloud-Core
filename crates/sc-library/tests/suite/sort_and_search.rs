use crate::common;

use common::{
    LIKES_FIRST, Script, encoded, get, loaded, ok, open, page, paged, playlist_urn, rig, settle,
    track_json, urn,
};
use sc_app::Change;
use serde_json::{Value, json};

fn tracks_path(id: i64) -> String {
    format!("/playlists/{}/tracks", encoded(&playlist_urn(id)))
}

fn tracks_page(id: i64) -> String {
    format!("{}?limit=200&page=0", tracks_path(id))
}

fn tracks_list(id: i64) -> String {
    format!("playlist_tracks:{}", playlist_urn(id))
}

fn rich_track(
    id: i64,
    title: &str,
    artist: &str,
    duration: u32,
    plays: u32,
    likes: u32,
    released: Option<&str>,
) -> Value {
    let mut track = track_json(id);
    track["title"] = json!(title);
    track["user"]["username"] = json!(artist);
    track["duration"] = json!(duration);
    track["playback_count"] = json!(plays);
    track["favoritings_count"] = json!(likes);
    track["reposts_count"] = json!(likes / 2);
    if let Some(date) = released {
        track["release_date"] = json!(date);
    }
    track
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn likes_and_playlists_come_out_sorted_and_resort_once_without_flicker() {
    let mut first = rich_track(
        1,
        "Track 10",
        "Account",
        300_000,
        50,
        10,
        Some("2022-01-01"),
    );
    first["enrichment"] = json!({
        "state": "done",
        "upload_kind": "original",
        "availability": "indexed",
        "primary_artist": {
            "id": "artist-1", "name": "Zed", "source": "mb", "confidence": 0.9, "verified": true
        },
        "participants": [],
    });
    let tracks = vec![
        first,
        rich_track(2, "Track 2", "Alpha", 120_000, 500, 90, Some("2025-06-01")),
        rich_track(3, "Cafe", "Beta", 200_000, 200, 40, None),
    ];
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [paged(tracks.clone(), false, Value::Null)])
        .on(&tracks_page(1), [paged(tracks, false, Value::Null)]))
    .await;
    rig.sign_in().await;

    rig.call("settings.patch", json!({ "likes_sort": "title" }))
        .await;
    let mut bus = rig.app.store().bus().subscribe();
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 3).await;
    assert_eq!(rig.items("likes"), [urn(3), urn(2), urn(1)]);
    let initial_writes: Vec<Value> = std::iter::from_fn(|| bus.try_recv().ok())
        .filter_map(|change| match change {
            Change::Slice(slice) if &*slice.key == "list:likes" => {
                Some(slice.value["items"].clone())
            }
            _ => None,
        })
        .filter(|items| !items.as_array().unwrap().is_empty())
        .collect();
    assert_eq!(initial_writes, vec![json!([urn(3), urn(2), urn(1)])]);

    let mut resort_bus = rig.app.store().bus().subscribe();
    rig.call("settings.patch", json!({ "likes_sort": "plays" }))
        .await;
    settle("resorted likes by plays", || {
        rig.items("likes") == [urn(2), urn(3), urn(1)]
    })
    .await;
    let resort_writes: Vec<Value> = std::iter::from_fn(|| resort_bus.try_recv().ok())
        .filter_map(|change| match change {
            Change::Slice(slice) if &*slice.key == "list:likes" => {
                Some(slice.value["items"].clone())
            }
            _ => None,
        })
        .collect();
    assert_eq!(resort_writes, vec![json!([urn(2), urn(3), urn(1)])]);

    rig.call("settings.patch", json!({ "likes_sort": "released" }))
        .await;
    settle("resorted likes by released", || {
        rig.items("likes") == [urn(2), urn(1), urn(3)]
    })
    .await;

    rig.call("library.play", json!({ "key": { "list": "likes" } }))
        .await;
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(2), urn(1), urn(3)]));
    assert!(queue["context"].is_null());

    open(
        &rig,
        json!({ "list": "playlist_tracks", "urn": playlist_urn(1) }),
    )
    .await;
    loaded(&rig, &tracks_list(1), 3).await;
    assert_eq!(rig.items(&tracks_list(1)), [urn(1), urn(2), urn(3)]);

    let pl_key = format!("list:{}", tracks_list(1));
    let mut pl_bus = rig.app.store().bus().subscribe();
    rig.call(
        "settings.set_playlist_sort",
        json!({ "urn": playlist_urn(1), "sort": "artist" }),
    )
    .await;
    settle("resorted playlist by artist", || {
        rig.items(&tracks_list(1)) == [urn(2), urn(3), urn(1)]
    })
    .await;
    let pl_writes: Vec<Value> = std::iter::from_fn(|| pl_bus.try_recv().ok())
        .filter_map(|change| match change {
            Change::Slice(slice) if *slice.key == pl_key => Some(slice.value["items"].clone()),
            _ => None,
        })
        .collect();
    assert_eq!(pl_writes, vec![json!([urn(2), urn(3), urn(1)])]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn search_play_follows_search_playback_setting() {
    let similar = json!({
        "tracks": [{ "id": 99, "urn": urn(99), "track": track_json(99) }],
        "cursor": "c1",
    });
    let vibe = json!({
        "items": [track_json(5), track_json(6)],
        "atmosphere": { "topGenres": [] },
        "status": "ready",
    });
    let rig = rig(Script::default()
        .on(
            "/search/db/tracks?limit=20&page=0&q=lofi",
            [page([1, 2, 3], false)],
        )
        .on("/search/vibe?q=chill&limit=48", [ok(&vibe.to_string())])
        .on(
            &format!("/recommendations/wave/from-track/{}", encoded(&urn(2))),
            [ok(&similar.to_string())],
        ))
    .await;
    rig.sign_in().await;

    let key = json!({ "list": "search_tracks", "mode": "catalog", "q": "lofi" });
    open(&rig, key.clone()).await;
    loaded(&rig, "search_tracks:catalog:lofi:", 3).await;

    rig.call("library.play", json!({ "key": key, "start": urn(2) }))
        .await;
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(1), urn(2), urn(3)]));
    assert!(queue["context"].is_null());

    rig.call("settings.patch", json!({ "search_playback": "similar" }))
        .await;
    rig.call("library.play", json!({ "key": key, "start": urn(2) }))
        .await;
    settle("similar wave appended", || {
        get(&rig.app, "player.queue").is_some_and(|queue| {
            queue["context"]["kind"] == "similar" && queue["tracks"] == json!([urn(2), urn(99)])
        })
    })
    .await;

    let vibe_key = json!({ "list": "search_tracks", "mode": "vibe", "q": "chill" });
    open(&rig, vibe_key.clone()).await;
    loaded(&rig, "search_tracks:vibe:chill:", 2).await;
    rig.call("library.play", json!({ "key": vibe_key, "start": urn(5) }))
        .await;
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(5), urn(6)]));
    assert!(queue["context"].is_null());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn filter_matches_across_artist_and_title_and_keeps_sort_order() {
    let tracks = vec![
        rich_track(1, "Night Drive", "Alpha", 200_000, 10, 1, None),
        rich_track(2, "Morning Light", "Alpha", 180_000, 20, 2, None),
        rich_track(3, "Alpha Signal", "Beta", 150_000, 30, 3, None),
    ];
    let rig = rig(Script::default().on(LIKES_FIRST, [paged(tracks, false, Value::Null)])).await;
    rig.sign_in().await;
    rig.call("settings.patch", json!({ "likes_sort": "title" }))
        .await;
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 3).await;

    let key = sc_library::ListKey::Likes;
    assert_eq!(rig.library.filter(&key, "alpha night"), vec![urn(1)]);
    assert_eq!(
        rig.library.filter(&key, "alpha"),
        vec![urn(3), urn(2), urn(1)]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn title_and_duration_ties_use_clean_display_metadata() {
    let tracks = vec![
        rich_track(1, "Alpha - Zebra", "Alpha", 90_000, 1, 1, None),
        rich_track(2, "Zulu - Écho 10", "Zulu", 100_000, 1, 1, None),
        rich_track(
            3,
            "Zulu - Echo 2 [Official Audio]",
            "Zulu",
            100_000,
            1,
            1,
            None,
        ),
    ];
    let rig = rig(Script::default().on(LIKES_FIRST, [paged(tracks, false, Value::Null)])).await;
    rig.sign_in().await;
    rig.call("settings.patch", json!({ "likes_sort": "title" }))
        .await;
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 3).await;
    assert_eq!(rig.items("likes"), [urn(3), urn(2), urn(1)]);
    rig.call("settings.patch", json!({ "likes_sort": "duration" }))
        .await;
    settle("resorted by duration", || {
        rig.items("likes") == [urn(1), urn(3), urn(2)]
    })
    .await;
    assert_eq!(rig.items("likes"), [urn(1), urn(3), urn(2)]);
}
