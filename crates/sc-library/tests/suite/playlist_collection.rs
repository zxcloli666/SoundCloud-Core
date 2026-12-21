use crate::common;

use common::{
    Script, encoded, get, hit_body, loaded, ok, open, page, playlist_urn, rig, settle, track_json,
    urn,
};
use sc_library::{Library, ListKey};
use sc_player::Player;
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

fn tracks_key(id: i64) -> Value {
    json!({ "list": "playlist_tracks", "urn": playlist_urn(id) })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn move_playlist_track_reorders_by_index_with_duplicates() {
    let rig = rig(Script::default()
        .on(&tracks_page(1), [page([1, 2, 1, 3], false)])
        .on(&format!("POST {}", tracks_path(1)), [ok("{}")]))
    .await;
    rig.sign_in().await;
    open(&rig, tracks_key(1)).await;
    loaded(&rig, &tracks_list(1), 4).await;

    let moved = rig
        .call(
            "library.playlist_move_track",
            json!({ "playlist": playlist_urn(1), "from": 2, "to": 0 }),
        )
        .await;
    assert_eq!(moved, json!(true));

    let items = get(&rig.app, &format!("list:{}", tracks_list(1))).unwrap()["items"].clone();
    assert_eq!(items, json!([urn(1), urn(1), urn(2), urn(3)]));

    let bodies = hit_body(&rig, "POST", &tracks_path(1));
    assert_eq!(bodies.len(), 1);
    assert_eq!(
        bodies[0],
        json!({ "order": [urn(1), urn(1), urn(2), urn(3)] })
    );

    let noop = rig
        .call(
            "library.playlist_move_track",
            json!({ "playlist": playlist_urn(1), "from": 1, "to": 1 }),
        )
        .await;
    assert_eq!(noop, json!(false));

    let oob = rig
        .call(
            "library.playlist_move_track",
            json!({ "playlist": playlist_urn(1), "from": 0, "to": 99 }),
        )
        .await;
    assert_eq!(oob, json!(false));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn play_at_and_toggle_collection_play_respect_album_wanted_and_duplicates() {
    let mut t1 = track_json(10);
    t1["title"] = json!("First");
    let mut t2 = track_json(11);
    t2["title"] = json!("Second");
    let mut t3 = track_json(12);
    t3["title"] = json!("Wanted");
    t3["enrichment"] = json!({ "availability": "wanted" });
    let album_body = json!({
        "id": "alb-1",
        "title": "Test Album",
        "type": "album",
        "tracks": [t1, t2, t3],
        "artists": []
    })
    .to_string();

    let rig = rig(Script::default()
        .on(&tracks_page(1), [page([1, 2, 1], false)])
        .on("/albums/alb-1", [ok(&album_body)]))
    .await;
    rig.sign_in().await;
    open(&rig, tracks_key(1)).await;
    loaded(&rig, &tracks_list(1), 3).await;

    let library = rig.app.state::<Library>().clone();
    let player = rig.app.state::<Player>().clone();
    let pl_key = ListKey::PlaylistTracks {
        urn: playlist_urn(1),
    };

    assert!(library.play_at(&pl_key, None, 2).await);
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(1)));
    assert_eq!(player.queue().index, Some(2));

    assert!(library.toggle_collection_play(&pl_key, None, false).await);
    assert!(!player.now().playing);
    assert!(library.toggle_collection_play(&pl_key, None, false).await);
    assert!(player.now().playing);

    let alb_key = ListKey::Album { id: "alb-1".into() };
    open(&rig, json!({ "list": "album", "id": "alb-1" })).await;
    settle("album loaded", || {
        get(&rig.app, "list:album:alb-1")
            .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
            .is_some_and(|a| a.len() == 3)
    })
    .await;

    assert!(library.toggle_collection_play(&alb_key, None, false).await);
    assert_eq!(player.queue().tracks.len(), 2);
    assert_eq!(player.queue().tracks, vec![urn(10), urn(11)]);
    assert!(library.play_at(&alb_key, None, 1).await);
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(11)));
    assert_eq!(player.queue().index, Some(1));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_refetch_after_put_does_not_overwrite_confirmed_playlist_edits() {
    let pl_path = format!("/playlists/{}", encoded(&playlist_urn(1)));
    let user_pl = format!("/users/{}/playlists?limit=30&page=0", encoded(&urn_user(1)));
    let stale_pl = json!({
        "id": 1,
        "urn": playlist_urn(1),
        "title": "Old Title",
        "description": "Old Desc",
        "sharing": "public",
        "track_count": 3,
        "user": { "id": 1, "urn": urn_user(1), "username": "owner" }
    });
    let stale_list = json!({
        "collection": [{
            "id": 1,
            "urn": playlist_urn(1),
            "title": "Old Title",
            "sharing": "public",
            "track_count": 3,
            "user": { "id": 1, "urn": urn_user(1), "username": "owner" }
        }],
        "has_more": false
    });
    let rig = rig(Script::default()
        .on(&format!("GET {pl_path}"), [ok(&stale_pl.to_string())])
        .on(&user_pl, [ok(&stale_list.to_string())])
        .on(&tracks_page(1), [page([1, 2, 3], false)])
        .on(&format!("PUT {pl_path}"), [ok("{}")])
        .on(&format!("PUT {pl_path}/sharing"), [ok("{}")])
        .on(&format!("POST {}", tracks_path(1)), [ok("{}")]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "playlist", "urn": playlist_urn(1) })).await;
    open(
        &rig,
        json!({ "list": "user_playlists", "urn": urn_user(1) }),
    )
    .await;
    open(&rig, tracks_key(1)).await;
    loaded(&rig, &format!("playlist:{}", playlist_urn(1)), 1).await;
    loaded(&rig, &format!("user_playlists:{}", urn_user(1)), 1).await;
    loaded(&rig, &tracks_list(1), 3).await;

    let pl_key = format!("playlist:{}", playlist_urn(1));
    let pl_list = format!("list:playlist:{}", playlist_urn(1));
    let user_pl_list = format!("list:user_playlists:{}", urn_user(1));
    let tracks_slice = format!("list:{}", tracks_list(1));
    let user_pl_path = format!("/users/{}/playlists", encoded(&urn_user(1)));
    let list_idle = |key: &str| get(&rig.app, key).is_some_and(|view| view["fetching"] == false);

    let mut bus = rig.app.store().bus().subscribe();
    let before_pl = rig.writes("GET", &pl_path);
    let before_user = rig.writes("GET", &user_pl_path);

    rig.call(
        "library.playlist_details",
        json!({ "playlist": playlist_urn(1), "title": "New Title", "description": "" }),
    )
    .await;
    settle("stale details refetches landed", || {
        rig.writes("GET", &pl_path) > before_pl
            && rig.writes("GET", &user_pl_path) > before_user
            && list_idle(&pl_list)
            && list_idle(&user_pl_list)
    })
    .await;
    let entity = get(&rig.app, &pl_key).unwrap();
    assert_eq!(entity["title"], "New Title");
    assert_eq!(entity["description"], Value::Null);
    assert_eq!(count_slice_changes(&mut bus, &pl_key), 1);

    let before_pl = rig.writes("GET", &pl_path);
    let before_user = rig.writes("GET", &user_pl_path);
    rig.call(
        "library.playlist_sharing",
        json!({ "urn": playlist_urn(1), "sharing": "private" }),
    )
    .await;
    settle("stale sharing refetch landed", || {
        rig.writes("GET", &pl_path) > before_pl
            && rig.writes("GET", &user_pl_path) > before_user
            && list_idle(&pl_list)
            && list_idle(&user_pl_list)
    })
    .await;
    assert_eq!(get(&rig.app, &pl_key).unwrap()["sharing"], "private");
    assert_eq!(count_slice_changes(&mut bus, &pl_key), 1);

    let before_pl = rig.writes("GET", &pl_path);
    rig.call(
        "library.playlist_remove",
        json!({ "playlist": playlist_urn(1), "track": urn(2) }),
    )
    .await;
    settle("stale remove refetch landed", || {
        rig.writes("GET", &pl_path) > before_pl && list_idle(&pl_list)
    })
    .await;
    assert_eq!(get(&rig.app, &pl_key).unwrap()["track_count"], 2);
    assert_eq!(count_slice_changes(&mut bus, &pl_key), 1);

    let before_tr = rig.writes("GET", &tracks_path(1));
    let before_pl = rig.writes("GET", &pl_path);
    let moved = rig
        .call(
            "library.playlist_move_track",
            json!({ "playlist": playlist_urn(1), "from": 0, "to": 1 }),
        )
        .await;
    assert_eq!(moved, json!(true));
    settle("stale reorder refetch landed", || {
        rig.writes("GET", &tracks_path(1)) > before_tr
            && rig.writes("GET", &pl_path) > before_pl
            && list_idle(&tracks_slice)
            && list_idle(&pl_list)
    })
    .await;
    let items = get(&rig.app, &tracks_slice).unwrap()["items"].clone();
    assert_eq!(items, json!([urn(3), urn(1)]));
}

fn urn_user(id: i64) -> String {
    format!("soundcloud:users:{id}")
}

fn count_slice_changes(
    bus: &mut tokio::sync::broadcast::Receiver<sc_app::Change>,
    key: &str,
) -> usize {
    let mut n = 0;
    while let Ok(msg) = bus.try_recv() {
        if let sc_app::Change::Slice(ch) = msg
            && ch.key.as_ref() == key
        {
            n += 1;
        }
    }
    n
}
