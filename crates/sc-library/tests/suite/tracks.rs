use crate::common;

use common::{
    LIKES_FIRST, Script, comment_json, encoded, failing, get, hit_body, loaded, ok, open, page,
    paged, rig, settle, status, track_json, urn,
};
use sc_api::testing::Gate;
use serde_json::{Value, json};

fn track_path(id: i64) -> String {
    format!("/tracks/{}", encoded(&urn(id)))
}

fn comments_page(id: i64, page: usize, limit: usize) -> String {
    format!("{}/comments?limit={limit}&page={page}", track_path(id))
}

fn artist_tracks(id: i64) -> String {
    format!(
        "/users/{}/tracks?limit=30&page=0",
        encoded(&format!("soundcloud:users:{id}"))
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_track_edit_shows_in_every_list_through_the_shared_entity() {
    let mut edited = track_json(1);
    edited["title"] = json!("New title");
    edited["genre"] = json!("Pop");
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [page([1, 2], false)])
        .on(
            &format!("GET {}", track_path(1)),
            [ok(&track_json(1).to_string()), ok(&edited.to_string())],
        )
        .on(
            &artist_tracks(1),
            [
                page([1], false),
                paged(vec![edited.clone()], false, Value::Null),
            ],
        )
        .on(
            &format!("PUT {}", track_path(1)),
            [status(404, "not_found"), ok("{}")],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    open(&rig, json!({ "list": "track", "urn": urn(1) })).await;
    open(
        &rig,
        json!({ "list": "user_tracks", "urn": "soundcloud:users:1" }),
    )
    .await;
    loaded(&rig, "likes", 2).await;
    loaded(&rig, &format!("track:{}", urn(1)), 1).await;
    loaded(&rig, "user_tracks:soundcloud:users:1", 1).await;
    let edit = json!({
        "urn": urn(1),
        "details": { "title": "New title", "description": "", "genre": "Pop", "tags": ["deep house", "chill", " "] },
    });
    assert_eq!(
        failing(&rig, "library.track_details", edit.clone()).await,
        "not_synced_yet"
    );
    assert_eq!(rig.track(&urn(1))["title"], "track 1");
    rig.call("library.track_details", edit).await;
    assert_eq!(rig.track(&urn(1))["title"], "New title");
    assert_eq!(rig.track(&urn(1))["tag_list"], "\"deep house\" chill");
    assert_eq!(
        hit_body(&rig, "PUT", &track_path(1))[1],
        json!({ "track": { "title": "New title", "description": "", "genre": "Pop", "tag_list": "\"deep house\" chill" } })
    );
    settle("lists refetched", || {
        rig.writes("GET", &track_path(1)) >= 2
            && rig.hits(&artist_tracks(1).replace("?limit=30&page=0", "")) >= 2
    })
    .await;
    assert_eq!(rig.track(&urn(1))["title"], "New title");
    assert_eq!(rig.items("likes"), [urn(1), urn(2)]);
    assert_eq!(rig.items(&format!("track:{}", urn(1))), [urn(1)]);
    assert_eq!(rig.items("user_tracks:soundcloud:users:1"), [urn(1)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sharing_and_delete_change_the_track_everywhere() {
    let rig = rig(Script::default().on(LIKES_FIRST, [page([1, 2], false)])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "likes" })).await;
    loaded(&rig, "likes", 2).await;
    rig.call(
        "library.track_sharing",
        json!({ "urn": urn(1), "sharing": "private" }),
    )
    .await;
    assert_eq!(rig.track(&urn(1))["sharing"], "private");
    assert_eq!(
        hit_body(&rig, "PUT", &format!("{}/sharing", track_path(1))),
        [json!({ "sharing": "private" })]
    );
    rig.call("library.track_delete", json!({ "urn": urn(1) }))
        .await;
    assert_eq!(rig.items("likes"), [urn(2)]);
    assert_eq!(rig.writes("DELETE", &track_path(1)), 1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comments_page_on_and_a_post_shows_at_once_then_rolls_back_on_error() {
    let posted = comment_json(10, Some(4000), "mine");
    let saving = Gate::closed();
    let rig = rig(Script::default()
        .on(
            &comments_page(1, 0, 20),
            [paged(
                vec![
                    comment_json(1, Some(1000), "one"),
                    comment_json(2, None, "two"),
                ],
                true,
                Value::Null,
            )],
        )
        .on(
            &comments_page(1, 1, 20),
            [paged(
                vec![comment_json(3, None, "three")],
                false,
                Value::Null,
            )],
        )
        .on(
            &format!("GET {}", track_path(1)),
            [ok(&track_json(1).to_string())],
        )
        .on(
            &format!("POST {}/comments", track_path(1)),
            [
                ok(&posted.to_string()).until(&saving),
                status(422, "comment_rejected"),
            ],
        ))
    .await;
    rig.sign_in().await;
    let key = json!({ "list": "comments", "urn": urn(1) });
    let list = format!("comments:{}", urn(1));
    open(&rig, json!({ "list": "track", "urn": urn(1) })).await;
    loaded(&rig, &format!("track:{}", urn(1)), 1).await;
    open(&rig, key.clone()).await;
    loaded(&rig, &list, 2).await;
    assert_eq!(
        get(&rig.app, &format!("list:{list}")).unwrap()["kind"],
        "comment"
    );
    rig.call("library.more", json!({ "key": key })).await;
    loaded(&rig, &list, 3).await;
    let first = get(&rig.app, "comment:soundcloud:comments:1").unwrap();
    assert_eq!(first["body"], "one");
    let app = rig.app.clone();
    let post = json!({ "track": urn(1), "body": "  mine ", "timestamp": 4000 });
    let posting = tokio::spawn(async move { app.dispatch("library.comment_post", post).await });
    settle("pending row", || {
        rig.items(&list).first().is_some_and(|top| {
            top.starts_with("pending:comment:")
                && get(&rig.app, &format!("comment:{top}"))
                    .is_some_and(|comment| comment["body"] == "mine")
        }) && rig.track(&urn(1))["comment_count"] == 1
    })
    .await;
    let pending = rig.items(&list)[0].clone();
    saving.open();
    let saved = posting.await.unwrap().unwrap();
    assert_eq!(saved, "soundcloud:comments:10");
    assert_eq!(rig.items(&list)[0], "soundcloud:comments:10");
    assert_eq!(rig.items(&list).len(), 4);
    assert!(get(&rig.app, &format!("comment:{pending}")).is_none());
    assert_eq!(
        hit_body(&rig, "POST", &format!("{}/comments", track_path(1)))[0],
        json!({ "comment": { "body": "mine", "timestamp": 4000 } })
    );
    let again = json!({ "track": urn(1), "body": "second" });
    assert_eq!(failing(&rig, "library.comment_post", again).await, "failed");
    assert_eq!(rig.items(&list).len(), 4);
    assert!(
        !rig.items(&list)
            .iter()
            .any(|item| item.starts_with("pending:"))
    );
    let count = rig.track(&urn(1))["comment_count"].clone();
    assert!(count == 1 || count.is_null());
    let blank = json!({ "track": urn(1), "body": "   " });
    assert_eq!(
        failing(&rig, "library.comment_post", blank).await,
        "empty_comment"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn timed_comments_keep_only_timed_text_in_clock_order() {
    let all = format!("{}/comments", track_path(2));
    let rig = rig(Script::default()
        .on(
            &comments_page(1, 0, 50),
            [paged(
                vec![
                    comment_json(1, Some(5000), "late"),
                    comment_json(2, None, "plain"),
                    comment_json(3, Some(1000), "early"),
                    comment_json(4, Some(2000), "   "),
                ],
                true,
                Value::Null,
            )],
        )
        .on(
            &comments_page(1, 1, 50),
            [paged(
                vec![comment_json(5, Some(3000), "mid")],
                false,
                Value::Null,
            )],
        )
        .on(
            &all,
            [paged(
                vec![comment_json(6, Some(10), "loop")],
                true,
                Value::Null,
            )],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "timed_comments", "urn": urn(1) })).await;
    let list = format!("timed_comments:{}", urn(1));
    loaded(&rig, &list, 3).await;
    assert_eq!(
        rig.items(&list),
        [
            "soundcloud:comments:3",
            "soundcloud:comments:5",
            "soundcloud:comments:1"
        ]
    );
    assert_eq!(
        get(&rig.app, &format!("list:{list}")).unwrap()["more"],
        false
    );
    open(&rig, json!({ "list": "timed_comments", "urn": urn(2) })).await;
    loaded(&rig, &format!("timed_comments:{}", urn(2)), 1).await;
    assert_eq!(rig.hits(&all), 6);
}
