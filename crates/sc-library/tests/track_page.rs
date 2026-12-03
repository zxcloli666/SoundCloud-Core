#![recursion_limit = "256"]

mod common;

use common::{Script, encoded, get, loaded, ok, open, rig, settle, track_json, urn};
use sc_library::Library;
use serde_json::json;

fn track_path(id: i64) -> String {
    format!("/tracks/{}", encoded(&urn(id)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_refetch_after_put_does_not_overwrite_confirmed_track_edits() {
    let path = track_path(42);
    let mut stale = track_json(42);
    stale["title"] = json!("Old Track");
    stale["description"] = json!("Old Description");
    stale["genre"] = json!("Ambient");
    stale["tag_list"] = json!("old");
    stale["sharing"] = json!("public");
    stale["comment_count"] = json!(3);

    let rig = rig(Script::default()
        .on(&format!("GET {path}"), [ok(&stale.to_string())])
        .on(&format!("PUT {path}"), [ok("{}")])
        .on(&format!("PUT {path}/sharing"), [ok("{}")])
        .on(
            &format!("POST {path}/comments"),
            [ok(&json!({
                "id": 99,
                "urn": "soundcloud:comments:99",
                "body": "Fresh note",
                "created_at": "2026-12-03T10:00:00Z",
                "timestamp": 12000,
                "track_id": 42,
                "user": { "id": 1, "urn": "soundcloud:users:1", "username": "me" }
            })
            .to_string())],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "track", "urn": urn(42) })).await;
    loaded(&rig, &format!("track:{}", urn(42)), 1).await;

    let entity_key = format!("track:{}", urn(42));
    let mut bus = rig.app.store().bus().subscribe();
    let before = rig.writes("GET", &path);

    rig.call(
        "library.track_details",
        json!({
            "urn": urn(42),
            "details": {
                "title": "New Track",
                "description": "Updated notes",
                "genre": "Synthwave",
                "tags": ["night drive", "retro"]
            }
        }),
    )
    .await;
    settle("stale details refetch landed", || {
        rig.writes("GET", &path) > before
    })
    .await;
    let entity = get(&rig.app, &entity_key).unwrap();
    assert_eq!(entity["title"], "New Track");
    assert_eq!(entity["description"], "Updated notes");
    assert_eq!(entity["genre"], "Synthwave");
    assert_eq!(entity["tag_list"], "\"night drive\" retro");
    assert_eq!(count_slice_changes(&mut bus, &entity_key), 1);

    let before = rig.writes("GET", &path);
    rig.call(
        "library.track_sharing",
        json!({ "urn": urn(42), "sharing": "private" }),
    )
    .await;
    settle("stale sharing refetch landed", || {
        rig.writes("GET", &path) > before
    })
    .await;
    assert_eq!(get(&rig.app, &entity_key).unwrap()["sharing"], "private");
    assert_eq!(count_slice_changes(&mut bus, &entity_key), 1);

    let before = rig.writes("GET", &path);
    rig.call(
        "library.comment_post",
        json!({ "track": urn(42), "body": "Fresh note", "timestamp": 12000 }),
    )
    .await;
    settle("stale comment_count refetch landed", || {
        rig.writes("GET", &path) > before
    })
    .await;
    assert_eq!(get(&rig.app, &entity_key).unwrap()["comment_count"], 4);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn stale_refetch_after_post_comment_keeps_count_and_does_not_republish_track() {
    let track_path = format!("/tracks/{}", encoded(&urn(70)));
    let comments_path = format!("/tracks/{}/comments", encoded(&urn(70)));
    let mut base = track_json(70);
    base["comment_count"] = json!(5);
    let stale_body = base.to_string();
    let created = json!({
        "id": 9001, "urn": "soundcloud:comments:9001", "body": "Nice drop",
        "created_at": "2026-12-03T12:00:00Z", "timestamp": 12000, "track_id": 70,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "me" }
    })
    .to_string();

    let rig = rig(Script::default()
        .on(&track_path, [ok(&stale_body), ok(&stale_body)])
        .on(&comments_path, [ok(&created)])
        .on(
            &format!("{comments_path}?limit=20&page=0"),
            [ok(r#"{"collection":[],"has_more":false}"#)],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "track", "urn": urn(70) })).await;
    open(&rig, json!({ "list": "comments", "urn": urn(70) })).await;
    let key = format!("track:{}", urn(70));
    settle("track 70 loaded", || get(&rig.app, &key).is_some()).await;

    let mut bus = rig.app.store().bus().subscribe();
    let library = rig.app.state::<Library>().clone();
    assert!(
        library
            .post_comment(&urn(70), "Nice drop", Some(12_000))
            .await
            .is_ok()
    );
    settle("stale refetch landed", || {
        rig.server
            .hits()
            .iter()
            .filter(|h| h.path == track_path)
            .count()
            >= 2
    })
    .await;

    assert_eq!(get(&rig.app, &key).unwrap()["comment_count"], 6);
    assert_eq!(count_slice_changes(&mut bus, &key), 1);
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
