mod common;

use std::time::Duration;

use common::{
    Rig, Script, encoded, get, keys, page, paged, quiet, rig, rig_with, settle, timing, track_json,
    urn,
};
use sc_library::{ListKey, Timing};
use serde_json::{Value, json};

const LIKES: &str = "/me/likes/tracks";

fn likes_page(at: usize) -> String {
    format!("{LIKES}?limit=50&page={at}")
}

fn user_tracks(user: i64) -> String {
    format!(
        "/users/{}/tracks",
        encoded(&format!("soundcloud:users:{user}"))
    )
}

fn user_key(user: i64) -> ListKey {
    ListKey::UserTracks {
        urn: format!("soundcloud:users:{user}"),
    }
}

async fn open(rig: &Rig, key: Value) -> String {
    let opened = rig.call("library.open", json!({ "key": key })).await;
    opened.as_str().unwrap().to_string()
}

async fn loaded(rig: &Rig, list: &str, count: usize) {
    let app = rig.app.clone();
    let key = format!("list:{list}");
    settle(&key.clone(), move || {
        get(&app, &key).is_some_and(|view| {
            view["fetching"] == false && view["items"].as_array().map(Vec::len) == Some(count)
        })
    })
    .await;
}

#[tokio::test]
async fn a_list_pages_on_and_refreshes_every_loaded_page() {
    let rig = rig(Script::default()
        .on(&likes_page(0), [page([1, 2], true), page([4, 1], true)])
        .on(&likes_page(1), [page([3], false), page([2, 3], false)]))
    .await;
    rig.sign_in().await;
    assert_eq!(open(&rig, json!({ "list": "likes" })).await, "list:likes");
    loaded(&rig, "likes", 2).await;
    let view = get(&rig.app, "list:likes").unwrap();
    assert_eq!(view["more"], true);
    assert_eq!(view["kind"], "track");
    rig.call("library.more", json!({ "key": { "list": "likes" } }))
        .await;
    loaded(&rig, "likes", 3).await;
    assert_eq!(rig.items("likes"), vec![urn(1), urn(2), urn(3)]);
    assert_eq!(get(&rig.app, "list:likes").unwrap()["more"], false);
    rig.call("library.refresh", json!({ "key": { "list": "likes" } }))
        .await;
    let app = rig.app.clone();
    settle("refreshed", move || {
        get(&app, "list:likes").unwrap()["items"] == json!([urn(4), urn(1), urn(2), urn(3)])
    })
    .await;
    assert_eq!(rig.hits(LIKES), 4);
    assert_eq!(
        get(&rig.app, &format!("reaction:{}", urn(4))).unwrap()["liked"],
        true
    );
}

#[tokio::test]
async fn one_track_shared_by_two_lists_is_one_entity() {
    let mut renamed = track_json(1);
    renamed["title"] = json!("renamed");
    let rig = rig(Script::default()
        .on(&likes_page(0), [page([1, 2], false)])
        .on(&user_tracks(1), [paged(vec![renamed], false, Value::Null)]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 2).await;
    let entity = format!("track:{}", urn(1));
    assert_eq!(get(&rig.app, &entity).unwrap()["title"], "track 1");
    let list = rig.library.open(user_key(1));
    loaded(&rig, list.trim_start_matches("list:"), 1).await;
    assert_eq!(get(&rig.app, &entity).unwrap()["title"], "renamed");
    assert_eq!(rig.items("likes")[0], urn(1));
    assert_eq!(rig.items("user_tracks:soundcloud:users:1"), vec![urn(1)]);
    assert_eq!(get(&rig.app, &entity).unwrap()["playback_count"], 10);
}

#[tokio::test]
async fn a_stale_list_refetches_on_open_and_a_cold_one_does_not() {
    let rig = rig(Script::default()
        .on(&likes_page(0), [page([1], false)])
        .on("/dislikes", [page([2], false)]))
    .await;
    rig.sign_in().await;
    for _ in 0..2 {
        open(&rig, json!({ "list": "likes" })).await;
        open(&rig, json!({ "list": "dislikes" })).await;
        loaded(&rig, "dislikes", 1).await;
        loaded(&rig, "likes", 1).await;
        rig.library.close(&ListKey::Likes);
        rig.library.close(&ListKey::Dislikes);
    }
    assert_eq!(rig.hits(LIKES), 1);
    assert_eq!(rig.hits("/dislikes"), 2);
    assert_eq!(
        get(&rig.app, &format!("reaction:{}", urn(2))).unwrap()["disliked"],
        true
    );
}

#[tokio::test]
async fn idle_lists_are_dropped_and_their_tracks_freed() {
    let script = (1..=4).fold(Script::default(), |script, user| {
        script.on(
            &user_tracks(user),
            [page([user * 10, user * 10 + 1], false)],
        )
    });
    let rig = rig_with(
        script,
        Timing {
            gc: Duration::from_millis(40),
            idle_cap: 1,
            sweep: Duration::from_millis(20),
            ..timing()
        },
        |_| {},
    )
    .await;
    rig.sign_in().await;
    for user in 1..=4 {
        let list = rig.library.open(user_key(user));
        loaded(&rig, list.trim_start_matches("list:"), 2).await;
    }
    assert_eq!(keys(&rig.app, "track:").len(), 8);
    for user in 2..=4 {
        rig.library.close(&user_key(user));
    }
    let app = rig.app.clone();
    settle("swept", move || keys(&app, "track:").len() == 2).await;
    assert_eq!(
        keys(&rig.app, "track:"),
        vec![format!("track:{}", urn(10)), format!("track:{}", urn(11))]
    );
    assert_eq!(
        keys(&rig.app, "list:"),
        vec!["list:user_tracks:soundcloud:users:1".to_string()]
    );
    assert!(keys(&rig.app, "user:").contains(&format!("user:{}", common::ME)));
}

#[tokio::test]
async fn a_list_opened_before_sign_in_loads_after_it() {
    let rig = rig(Script::default().on(&likes_page(0), [page([1], false)])).await;
    open(&rig, json!({ "list": "likes" })).await;
    quiet(50).await;
    assert_eq!(rig.hits(LIKES), 0);
    assert_eq!(get(&rig.app, "list:likes").unwrap()["items"], json!([]));
    rig.sign_in().await;
    loaded(&rig, "likes", 1).await;
}

#[tokio::test]
async fn a_syncing_collection_probes_until_it_moves() {
    let syncing = json!({ "status": "refreshing" });
    let ready = json!({ "status": "ready", "lastCompletedAt": "2026-11-30T10:01:00Z" });
    let rig = rig(Script::default().on(
        &likes_page(0),
        [
            paged(vec![], false, syncing.clone()),
            paged(vec![], false, syncing),
            paged(vec![track_json(1)], false, ready.clone()),
            paged(vec![track_json(1)], false, ready),
        ],
    ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    let app = rig.app.clone();
    settle("syncing", move || {
        get(&app, "list:likes").is_some_and(|view| view["sync"]["state"] == "syncing")
    })
    .await;
    let app = rig.app.clone();
    settle("moved", move || {
        get(&app, "list:likes").is_some_and(|view| view["sync"]["state"] == "complete")
    })
    .await;
    assert_eq!(rig.items("likes"), vec![urn(1)]);
    assert!(
        rig.server
            .hits()
            .iter()
            .any(|hit| hit.path == format!("{LIKES}?limit=1&page=0"))
    );
}

#[tokio::test]
async fn a_failed_load_keeps_the_error_without_retrying_a_plain_refusal() {
    let rig = rig(Script::default().on(&likes_page(0), [common::status(403, "forbidden")])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    let app = rig.app.clone();
    settle("error", move || {
        get(&app, "list:likes").is_some_and(|view| view["error"]["status"] == 403)
    })
    .await;
    quiet(50).await;
    assert_eq!(rig.hits(LIKES), 1);
    assert_eq!(
        get(&rig.app, "list:likes").unwrap()["error"]["code"],
        "forbidden"
    );
}

#[tokio::test]
async fn a_list_stuck_in_a_sync_error_rechecks_when_the_app_comes_back() {
    let refused = json!({ "status": "ready", "errorCode": "private_profile" });
    let healthy = json!({ "status": "ready", "lastCompletedAt": "2026-11-01T00:00:00Z" });
    let rig = rig(Script::default()
        .on(
            &user_tracks(2),
            [paged(vec![track_json(1)], false, refused.clone())],
        )
        .on(
            &user_tracks(3),
            [paged(vec![track_json(2)], false, healthy)],
        )
        .on(
            &user_tracks(4),
            [paged(vec![track_json(3)], false, refused)],
        ))
    .await;
    rig.sign_in().await;
    for user in [2, 3, 4] {
        rig.library.open(user_key(user));
    }
    let server = &rig.server;
    settle("all loaded", || {
        [2, 3, 4]
            .iter()
            .all(|user| server.count(&user_tracks(*user)) == 1)
    })
    .await;
    rig.library.close(&user_key(4));
    let visible = |on: bool| rig.call("cache.set_visible", json!({ "visible": on }));
    visible(true).await;
    quiet(50).await;
    assert_eq!(rig.hits(&user_tracks(2)), 1);
    visible(false).await;
    visible(true).await;
    settle("the stuck list rechecked", || {
        server.count(&user_tracks(2)) == 2
    })
    .await;
    quiet(50).await;
    assert_eq!(rig.hits(&user_tracks(2)), 2);
    assert_eq!(rig.hits(&user_tracks(3)), 1);
    assert_eq!(rig.hits(&user_tracks(4)), 1);
}
