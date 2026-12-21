use crate::common;

use common::{
    Rig, Script, encoded, failing, get, hit_body, loaded, notices, ok, open, page, paged,
    playlist_json, playlist_urn, quiet, rig, settle, status, track_json, urn,
};
use sc_api::testing::Gate;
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

fn urns(ids: &[i64]) -> Vec<String> {
    ids.iter().map(|id| urn(*id)).collect()
}

async fn with_tracks(script: Script, ids: &[i64]) -> Rig {
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, tracks_key(1)).await;
    loaded(&rig, &tracks_list(1), ids.len()).await;
    rig
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_queued_create_refreshes_my_playlists_three_times() {
    let mine = "/me/playlists?limit=30&page=0";
    let rig = rig(Script::default()
        .on("POST /playlists", [ok(r#"{"status":"queued"}"#)])
        .on(mine, [paged(vec![playlist_json(1)], false, Value::Null)]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "my_playlists" })).await;
    loaded(&rig, "my_playlists", 1).await;
    let polls = rig.hits("/me/sync");
    let created = rig
        .call(
            "library.playlist_create",
            json!({ "title": "  Night  ", "tracks": [urn(1)] }),
        )
        .await;
    assert_eq!(created, json!({ "queued": true }));
    let body = &hit_body(&rig, "POST", "/playlists")[0];
    assert_eq!(
        body["playlist"],
        json!({ "title": "Night", "sharing": "public", "tracks": [{ "urn": urn(1) }] })
    );
    settle("sync woke", || rig.hits("/me/sync") > polls).await;
    settle("three refreshes", || rig.hits("/me/playlists") == 4).await;
    quiet(100).await;
    assert_eq!(rig.hits("/me/playlists"), 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn adding_is_shown_at_once_and_rolled_back_on_a_conflict() {
    let with = format!("/me/playlists/with/{}", encoded(&urn(3)));
    let conflict = Gate::closed();
    let rig = with_tracks(
        Script::default()
            .on(
                &tracks_page(1),
                [page([1, 2], false), page([3, 1, 2], false)],
            )
            .on(&with, [ok(r#"{"playlists":[]}"#)])
            .on(
                &format!("POST {}", tracks_path(1)),
                [
                    status(409, "playlist_revision_conflict").until(&conflict),
                    ok("{}"),
                ],
            ),
        &[1, 2],
    )
    .await;
    open(&rig, json!({ "list": "playlists_with", "urn": urn(3) })).await;
    settle("holders", || {
        get(&rig.app, &format!("list:playlists_with:{}", urn(3)))
            .is_some_and(|view| view["fetching"] == false)
    })
    .await;
    let add = json!({ "playlist": playlist_urn(1), "track": urn(3) });
    let app = rig.app.clone();
    let adding = tokio::spawn(async move { app.dispatch("library.playlist_add", add).await });
    settle("shown at once", || {
        rig.items(&tracks_list(1)) == urns(&[1, 2, 3])
            && rig.items(&format!("playlists_with:{}", urn(3))) == [playlist_urn(1)]
    })
    .await;
    conflict.open();
    let error = adding.await.unwrap().unwrap_err();
    assert_eq!(error.code, "playlist_revision_conflict");
    assert_eq!(rig.items(&tracks_list(1)), urns(&[1, 2]));
    assert!(rig.items(&format!("playlists_with:{}", urn(3))).is_empty());
    rig.call(
        "library.playlist_add",
        json!({ "playlist": playlist_urn(1), "track": urn(3), "place": "start" }),
    )
    .await;
    settle("refetched", || {
        rig.items(&tracks_list(1)) == urns(&[3, 1, 2])
    })
    .await;
    let bodies = hit_body(&rig, "POST", &tracks_path(1));
    assert_eq!(
        bodies,
        [json!({ "add": urn(3) }), json!({ "order": [urn(3)] })]
    );
    assert_eq!(
        rig.items(&format!("playlists_with:{}", urn(3))),
        [playlist_urn(1)]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_comes_back_where_it_was_when_the_write_fails() {
    let rig = with_tracks(
        Script::default()
            .on(&tracks_page(1), [page([1, 2, 3], false)])
            .on(
                &format!("POST {}", tracks_path(1)),
                [status(404, "gone"), ok("{}")],
            ),
        &[1, 2, 3],
    )
    .await;
    let remove = json!({ "playlist": playlist_urn(1), "track": urn(2) });
    let code = failing(&rig, "library.playlist_remove", remove.clone()).await;
    assert_eq!(code, "edit_failed");
    assert_eq!(rig.items(&tracks_list(1)), urns(&[1, 2, 3]));
    rig.call("library.playlist_remove", remove).await;
    assert_eq!(rig.items(&tracks_list(1)), urns(&[1, 3]));
    assert_eq!(
        hit_body(&rig, "POST", &tracks_path(1))[1],
        json!({ "remove": urn(2) })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_reorder_waits_for_the_last_move_and_restores_the_list_on_error() {
    let rig = with_tracks(
        Script::default()
            .on(
                &tracks_page(1),
                [page([1, 2, 3], false), page([3, 1, 2], false)],
            )
            .on(
                &format!("POST {}", tracks_path(1)),
                [status(409, "playlist_revision_conflict"), ok("{}")],
            ),
        &[1, 2, 3],
    )
    .await;
    let order = |ids: &[i64]| json!({ "playlist": playlist_urn(1), "tracks": urns(ids) });
    let (first, second) = tokio::join!(
        rig.app
            .dispatch("library.playlist_order", order(&[3, 2, 1])),
        rig.app
            .dispatch("library.playlist_order", order(&[2, 1, 3])),
    );
    assert_eq!(first.unwrap(), json!(false));
    assert_eq!(second.unwrap_err().code, "playlist_revision_conflict");
    assert_eq!(rig.items(&tracks_list(1)), urns(&[1, 2, 3]));
    assert_eq!(
        hit_body(&rig, "POST", &tracks_path(1)),
        [json!({ "order": urns(&[2, 1, 3]) })]
    );
    let saved = rig.call("library.playlist_order", order(&[3, 1, 2])).await;
    assert_eq!(saved, json!(true));
    assert_eq!(rig.items(&tracks_list(1)), urns(&[3, 1, 2]));
    settle("refetched after the write", || {
        rig.writes("GET", &tracks_path(1)) >= 2
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_copied_track_takes_the_first_copy_like_the_server() {
    let listed = vec![track_json(1), track_json(2), track_json(1)];
    let rig = with_tracks(
        Script::default()
            .on(&tracks_page(1), [paged(listed, false, Value::Null)])
            .on(
                &format!("POST {}", tracks_path(1)),
                [status(404, "gone"), ok("{}")],
            ),
        &[1, 2, 1],
    )
    .await;
    let remove = json!({ "playlist": playlist_urn(1), "track": urn(1) });
    failing(&rig, "library.playlist_remove", remove.clone()).await;
    assert_eq!(rig.items(&tracks_list(1)), urns(&[1, 2, 1]));
    rig.call("library.playlist_remove", remove).await;
    assert_eq!(rig.items(&tracks_list(1)), urns(&[2, 1]));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn copies_are_found_and_dropped_with_one_order_write() {
    let mut reupload = track_json(5);
    reupload["title"] = json!("Track 2!");
    reupload["user"]["username"] = json!("Artist 2");
    let listed = vec![track_json(1), track_json(2), track_json(1), reupload];
    let rig = with_tracks(
        Script::default()
            .on(
                &tracks_page(1),
                [paged(listed, false, Value::Null), page([1, 2], false)],
            )
            .on(&format!("POST {}", tracks_path(1)), [ok("{}")]),
        &[1, 2, 1, 5],
    )
    .await;
    let groups = rig
        .call(
            "library.playlist_duplicates",
            json!({ "urn": playlist_urn(1) }),
        )
        .await;
    assert_eq!(
        groups,
        json!([
            { "keep": urn(1), "copies": [{ "index": 2, "urn": urn(1), "same_track": true }] },
            { "keep": urn(2), "copies": [{ "index": 3, "urn": urn(5), "same_track": false }] },
        ])
    );
    let previous = rig
        .call(
            "library.playlist_drop_copies",
            json!({ "playlist": playlist_urn(1), "indices": [2, 3] }),
        )
        .await;
    assert_eq!(previous, json!(urns(&[1, 2, 1, 5])));
    assert_eq!(
        hit_body(&rig, "POST", &tracks_path(1)),
        [json!({ "order": urns(&[1, 2]) })]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn details_sharing_and_delete_reach_the_entity_the_lists_and_the_pins() {
    let path = format!("/playlists/{}", encoded(&playlist_urn(1)));
    let rig = rig(Script::default().on(
        "/me/likes/playlists?limit=30&page=0",
        [paged(
            vec![playlist_json(1), playlist_json(2)],
            false,
            Value::Null,
        )],
    ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "liked_playlists" })).await;
    loaded(&rig, "liked_playlists", 2).await;
    let mut bus = rig.app.store().bus().subscribe();
    rig.call(
        "library.playlist_details",
        json!({ "playlist": playlist_urn(1), "title": " Renamed ", "description": "" }),
    )
    .await;
    let entity = get(&rig.app, &format!("playlist:{}", playlist_urn(1))).unwrap();
    assert_eq!(entity["title"], "Renamed");
    assert_eq!(entity["description"], Value::Null);
    assert_eq!(
        hit_body(&rig, "PUT", &path),
        [json!({ "playlist": { "title": "Renamed", "description": "" } })]
    );
    rig.call(
        "library.playlist_sharing",
        json!({ "urn": playlist_urn(1), "sharing": "private" }),
    )
    .await;
    let entity = get(&rig.app, &format!("playlist:{}", playlist_urn(1))).unwrap();
    assert_eq!(entity["sharing"], "private");
    assert_eq!(
        hit_body(&rig, "PUT", &format!("{path}/sharing")),
        [json!({ "sharing": "private" })]
    );
    rig.call("library.playlist_delete", json!({ "urn": playlist_urn(1) }))
        .await;
    assert_eq!(rig.items("liked_playlists"), [playlist_urn(2)]);
    assert_eq!(rig.writes("DELETE", &path), 1);
    assert_eq!(
        notices(&mut bus),
        [
            json!({ "kind": "playlist_renamed", "urn": playlist_urn(1), "title": "Renamed" }),
            json!({ "kind": "playlist_deleted", "urn": playlist_urn(1) }),
        ]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_new_cover_is_sent_then_watched_until_it_shows_up() {
    let path = format!("/playlists/{}", encoded(&playlist_urn(1)));
    let mut drawn = playlist_json(1);
    drawn["artwork_url"] = json!("https://i1.sndcdn.com/new-large.jpg");
    let rig = rig(Script::default()
        .on(
            &format!("GET {path}"),
            [
                ok(&playlist_json(1).to_string()),
                ok(&playlist_json(1).to_string()),
                ok(&drawn.to_string()),
            ],
        )
        .on(
            &format!("PUT {path}/artwork"),
            [status(422, "artwork_too_small"), ok("{}")],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "playlist", "urn": playlist_urn(1) })).await;
    loaded(&rig, &format!("playlist:{}", playlist_urn(1)), 1).await;
    let cover = json!({ "playlist": playlist_urn(1), "image": "aGVsbG8=" });
    assert_eq!(
        failing(&rig, "library.cover_send", cover).await,
        "cover_failed"
    );
    let change = format!("cover_change:{}", playlist_urn(1));
    assert_eq!(
        get(&rig.app, &change).unwrap(),
        json!({ "phase": "failed", "problem": "too_small" })
    );
    rig.call("library.cover_retry", json!({ "urn": playlist_urn(1) }))
        .await;
    settle("the cover arrives", || get(&rig.app, &change).is_none()).await;
    assert!(rig.writes("GET", &path) >= 3);
    let entity = get(&rig.app, &format!("playlist:{}", playlist_urn(1))).unwrap();
    assert_eq!(entity["artwork_url"], "https://i1.sndcdn.com/new-large.jpg");
    assert_eq!(
        hit_body(&rig, "PUT", &format!("{path}/artwork"))[1],
        json!({ "image_data": "aGVsbG8=" })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pending_playlist_edits_show_as_sending_until_the_count_moves() {
    let sending = json!({ "status": "ready", "pendingOperations": 2, "lastOperationSequence": 3, "projectionTrackCount": 5 });
    let delivered = json!({ "status": "ready", "pendingOperations": 0, "lastOperationSequence": 4, "projectionTrackCount": 2 });
    let both = vec![track_json(1), track_json(2)];
    let rig = with_tracks(
        Script::default()
            .on(
                &tracks_page(1),
                [
                    paged(both.clone(), false, sending),
                    paged(both, false, delivered.clone()),
                ],
            )
            .on(
                &format!("{}?limit=1&page=0", tracks_path(1)),
                [paged(Vec::new(), false, delivered)],
            ),
        &[1, 2],
    )
    .await;
    let list = format!("list:{}", tracks_list(1));
    let sync = get(&rig.app, &list).unwrap()["sync"].clone();
    assert_eq!(sync["delivery"], "sending");
    assert_eq!(sync["track_count"], 5);
    settle("delivered", || {
        get(&rig.app, &list).is_some_and(|view| view["sync"]["delivery"].is_null())
    })
    .await;
    assert_eq!(get(&rig.app, &list).unwrap()["sync"]["track_count"], 2);
}
