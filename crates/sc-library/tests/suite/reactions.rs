use crate::common;

use common::{
    LIKES_FIRST, ME, Rig, Script, current, encoded, get, notices, ok, page, quiet, rig, settle,
    status, track, tracks, urn,
};
use sc_library::{DislikeUndo, ListKey, OrderList, OrderTarget};
use serde_json::{Value, json};

fn like_path(id: i64) -> String {
    format!("/likes/tracks/{}", encoded(&urn(id)))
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

async fn loaded(rig: &Rig, key: ListKey, count: usize) {
    let list = rig.library.open(key);
    let app = rig.app.clone();
    settle(&list.clone(), move || {
        get(&app, &list).is_some_and(|view| {
            view["fetching"] == false && view["items"].as_array().map(Vec::len) == Some(count)
        })
    })
    .await;
}

fn my_likes(rig: &Rig) -> Value {
    get(&rig.app, &format!("user:{ME}")).unwrap()["likes_count"].clone()
}

#[tokio::test]
async fn a_like_shows_at_once_and_lands_in_likes() {
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [page([1], false)])
        .on(&user_tracks(2), [page([2], false)]))
    .await;
    rig.sign_in().await;
    loaded(&rig, ListKey::Likes, 1).await;
    loaded(&rig, user_key(2), 1).await;
    assert!(rig.library.like(&urn(2), true).await);
    assert_eq!(rig.items("likes"), vec![urn(2), urn(1)]);
    assert_eq!(rig.reaction(&urn(2))["liked"], true);
    assert_eq!(my_likes(&rig), 11);
    assert_eq!(rig.writes("POST", &like_path(2)), 1);
    let server = &rig.server;
    settle("taste event", || server.count("/events") == 1).await;
}

#[tokio::test]
async fn a_like_and_an_unlike_reach_the_offline_index() {
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [page([1], false)])
        .on(&user_tracks(2), [page([2], false)]))
    .await;
    rig.sign_in().await;
    loaded(&rig, ListKey::Likes, 1).await;
    loaded(&rig, user_key(2), 1).await;
    assert_eq!(rig.offline_liked(), vec![urn(1)]);
    assert_eq!(rig.offline_track(&urn(2)).await, None);
    assert!(rig.library.like(&urn(2), true).await);
    assert_eq!(rig.offline_liked(), vec![urn(2), urn(1)]);
    let kept = rig.offline_track(&urn(2)).await.unwrap();
    assert_eq!(kept["title"], "track 2");
    assert!(rig.library.like(&urn(2), false).await);
    assert_eq!(rig.offline_liked(), vec![urn(1)]);
    assert!(!rig.library.like("local:tracks:9", true).await);
    assert_eq!(rig.offline_liked(), vec![urn(1)]);
    assert_eq!(rig.hits("/likes/tracks/local%3Atracks%3A9"), 0);
}

#[tokio::test]
async fn a_failed_like_rolls_back_without_a_second_taste_event() {
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [page([1], false)])
        .on(&user_tracks(2), [page([2], false)])
        .on(
            &format!("POST {}", like_path(2)),
            [status(403, "forbidden")],
        )
        .on(
            &format!("DELETE {}", like_path(1)),
            [status(403, "forbidden")],
        ))
    .await;
    rig.sign_in().await;
    loaded(&rig, ListKey::Likes, 1).await;
    loaded(&rig, user_key(2), 1).await;
    assert!(!rig.library.like(&urn(2), true).await);
    assert_eq!(rig.items("likes"), vec![urn(1)]);
    assert_eq!(rig.reaction(&urn(2)), Value::Null);
    assert_eq!(my_likes(&rig), 10);
    assert!(!rig.library.like(&urn(1), false).await);
    assert_eq!(rig.items("likes"), vec![urn(1)]);
    assert_eq!(rig.reaction(&urn(1))["liked"], true);
    assert_eq!(my_likes(&rig), 10);
    quiet(60).await;
    assert_eq!(rig.hits("/events"), 1);
}

#[tokio::test]
async fn a_dislike_reaches_the_player_and_can_be_undone() {
    let rig = rig(Script::default()).await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=4)), None);
    let undo = rig.call("library.dislike", json!({ "urn": urn(1) })).await;
    let undo: DislikeUndo = serde_json::from_value(undo).unwrap();
    assert_eq!(undo.index, Some(0));
    assert!(undo.done && !undo.liked);
    assert_eq!(current(&rig.player), Some(2));
    assert!(rig.library.set_disliked(&urn(3), true).await);
    rig.player.next();
    assert_eq!(current(&rig.player), Some(4));
    assert_eq!(get(&rig.app, "library.counts").unwrap()["disliked"], 2);
    rig.call("library.undo_dislike", json!({ "undo": undo }))
        .await;
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(rig.reaction(&urn(1)), Value::Null);
    let server = &rig.server;
    settle("undislike sent", || {
        server.hits().iter().any(|hit| {
            hit.method == "DELETE" && hit.path == format!("/dislikes/{}", encoded(&urn(1)))
        })
    })
    .await;
    rig.player.next();
    assert_eq!(current(&rig.player), Some(2));
    rig.player.next();
    assert_eq!(current(&rig.player), Some(4));
}

#[tokio::test]
async fn blocked_artists_and_keywords_hide_tracks_in_the_player() {
    let saved = json!({ "kind": "user", "id": "2", "name": "artist 2", "sc_user_ids": [], "created_at": "2026-11-30T00:00:00Z" });
    let rig = rig(Script::default()
        .on("PUT /blocked-artists/user/2", [ok(&saved.to_string())])
        .on("DELETE /blocked-artists/user/2", [status(403, "forbidden")]))
    .await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=5)), None);
    let entry = json!({ "kind": "user", "id": "2", "name": "artist 2", "avatarUrl": null, "scUserIds": [], "createdAt": null });
    assert_eq!(
        rig.call("library.block", json!({ "entry": entry })).await,
        true
    );
    let blocked = get(&rig.app, "library.blocked").unwrap();
    assert_eq!(blocked[0]["created_at"], "2026-11-30T00:00:00Z");
    assert_eq!(blocked[0]["sc_user_ids"], json!([]));
    rig.player.next();
    assert_eq!(current(&rig.player), Some(3));
    rig.app
        .dispatch("settings.patch", json!({ "blocked_keywords": ["Track 4"] }))
        .await
        .unwrap();
    let library = rig.library.clone();
    settle("keyword filter", move || library.hides(&track(4))).await;
    assert!(!rig.library.hides(&track(5)));
    rig.player.next();
    assert_eq!(current(&rig.player), Some(5));
    let unblock = json!({ "kind": "user", "id": "2" });
    assert_eq!(rig.call("library.unblock", unblock).await, false);
    assert_eq!(
        get(&rig.app, "library.blocked")
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(rig.library.hides(&track(2)));
}

#[tokio::test]
async fn a_full_quota_or_a_limit_answer_shows_the_limit_notice() {
    let superlike = |id: i64| format!("/superlikes/{}", encoded(&urn(id)));
    let rig = rig(Script::default()
        .on("/superlikes/quota", [ok(r#"{"used":0,"limit":1}"#)])
        .on(
            &format!("POST {}", superlike(1)),
            [ok(r#"{"superliked":true,"used":1,"limit":1}"#)],
        )
        .on(
            &format!("DELETE {}", superlike(1)),
            [ok(r#"{"superliked":false,"used":0,"limit":1}"#)],
        )
        .on(
            &format!("POST {}", superlike(3)),
            [status(402, "superlike_limit_reached")],
        ))
    .await;
    rig.sign_in().await;
    let mut bus = rig.app.store().bus().subscribe();
    assert!(rig.library.superlike(&urn(1), true).await);
    assert_eq!(
        rig.reaction(&urn(1)),
        json!({ "liked": true, "superliked": true, "disliked": false, "followed": false })
    );
    assert_eq!(
        get(&rig.app, "library.counts").unwrap()["superlikes"],
        json!({ "used": 1, "limit": 1 })
    );
    assert!(!rig.library.superlike(&urn(2), true).await);
    assert_eq!(rig.writes("POST", &superlike(2)), 0);
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "superlike_limit", "urn": urn(2) })]
    );
    assert!(rig.library.superlike(&urn(1), false).await);
    assert_eq!(rig.reaction(&urn(1))["superliked"], false);
    assert!(!rig.library.superlike(&urn(3), true).await);
    assert_eq!(rig.reaction(&urn(3)), Value::Null);
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "superlike_limit", "urn": urn(3) })]
    );
}

#[tokio::test]
async fn follows_and_saved_playlists_check_once_and_roll_back() {
    let user = "soundcloud:users:5";
    let playlist = "soundcloud:playlists:9";
    let rig = rig(Script::default()
        .on(
            &format!("/users/{}/followings/{}", encoded(ME), encoded(user)),
            [ok("true")],
        )
        .on(
            &format!("DELETE /me/followings/{}", encoded(user)),
            [status(403, "forbidden")],
        )
        .on(
            &format!("GET /likes/playlists/{}", encoded(playlist)),
            [ok(r#"{"liked":true}"#)],
        ))
    .await;
    rig.sign_in().await;
    rig.call("library.check", json!({ "urn": user })).await;
    rig.call("library.check", json!({ "urn": user })).await;
    rig.call("library.check", json!({ "urn": playlist })).await;
    assert_eq!(rig.reaction(user)["followed"], true);
    assert_eq!(rig.reaction(playlist)["liked"], true);
    assert_eq!(
        rig.hits(&format!(
            "/users/{}/followings/{}",
            encoded(ME),
            encoded(user)
        )),
        1
    );
    assert!(!rig.library.follow(user, false).await);
    assert_eq!(rig.reaction(user)["followed"], true);
    assert!(rig.library.like_playlist(playlist, false).await);
    assert_eq!(rig.reaction(playlist), Value::Null);
}

#[tokio::test]
async fn a_move_places_the_track_and_a_refused_one_restores_it() {
    let rig = rig(Script::default()
        .on(LIKES_FIRST, [page([1, 2, 3], false)])
        .on(
            "POST /me/likes/tracks/order",
            [ok("{}"), status(404, "like_not_found")],
        ))
    .await;
    rig.sign_in().await;
    loaded(&rig, ListKey::Likes, 3).await;
    assert_eq!(rig.offline_liked(), vec![urn(1), urn(2), urn(3)]);
    let mut bus = rig.app.store().bus().subscribe();
    assert!(
        rig.library
            .order(OrderList::Likes, &urn(3), OrderTarget::Top)
            .await
    );
    assert_eq!(rig.items("likes"), vec![urn(3), urn(1), urn(2)]);
    assert_eq!(rig.offline_liked(), vec![urn(3), urn(1), urn(2)]);
    let after = OrderTarget::After { urn: urn(2) };
    assert!(!rig.library.order(OrderList::Likes, &urn(1), after).await);
    assert_eq!(rig.items("likes"), vec![urn(3), urn(1), urn(2)]);
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "order_failed", "list": "likes", "changed": true })]
    );
    let bodies: Vec<Value> = rig
        .server
        .hits()
        .iter()
        .filter(|hit| hit.path == "/me/likes/tracks/order")
        .map(|hit| serde_json::from_str(&hit.body).unwrap())
        .collect();
    assert_eq!(
        bodies[0],
        json!({ "action": "move_to_top", "track": urn(3) })
    );
    assert_eq!(
        bodies[1],
        json!({ "action": "move_after", "track": urn(1), "after": urn(2) })
    );
    let server = &rig.server;
    settle("out of sync refetch", || {
        server.count("/me/likes/tracks") == 2
    })
    .await;
}

#[tokio::test]
async fn comment_likes_and_moments_read_write_and_roll_back() {
    let comment = "soundcloud:comments:9";
    let fire = "sc:interactiontypevalue:1f525";
    let likes = json!({ "comments": [{ "commentUrn": comment, "liked": false, "count": 2 }] });
    let moments = json!({ "moments": [{ "second": 5, "total": 2, "counts": [{ "valueUrn": fire, "count": 2 }], "own": null }] });
    let rig = rig(Script::default()
        .on(
            &format!("/tracks/{}/comments/likes", encoded(&urn(1))),
            [ok(&likes.to_string())],
        )
        .on(
            &format!("PUT /comments/{}/like", encoded(comment)),
            [status(404, "mobile_not_linked")],
        )
        .on(
            &format!("/tracks/{}/reactions", encoded(&urn(1))),
            [ok(&moments.to_string())],
        ))
    .await;
    rig.sign_in().await;
    let mut bus = rig.app.store().bus().subscribe();
    let read = json!({ "track": urn(1), "comments": [comment] });
    rig.call("library.comment_likes_read", read.clone()).await;
    rig.call("library.comment_likes_read", read).await;
    let key = format!("comment_like:{comment}");
    assert_eq!(
        get(&rig.app, &key).unwrap(),
        json!({ "liked": false, "count": 2 })
    );
    assert_eq!(
        rig.hits(&format!("/tracks/{}/comments/likes", encoded(&urn(1)))),
        1
    );
    assert!(!rig.library.like_comment(&urn(1), comment, true).await);
    assert_eq!(
        get(&rig.app, &key).unwrap(),
        json!({ "liked": false, "count": 2 })
    );
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "link_needed", "relink": false })]
    );
    rig.call(
        "library.moments_read",
        json!({ "track": urn(2), "duration_ms": 100_000 }),
    )
    .await;
    assert_eq!(
        rig.hits(&format!("/tracks/{}/reactions", encoded(&urn(2)))),
        0
    );
    let rig = common::rig(Script::default().on(
        &format!("/tracks/{}/reactions", encoded(&urn(1))),
        [ok(&moments.to_string())],
    ))
    .await;
    rig.sign_in().await;
    rig.call(
        "library.moments_read",
        json!({ "track": urn(1), "duration_ms": 100_000 }),
    )
    .await;
    assert_eq!(
        rig.hits(&format!("/tracks/{}/reactions", encoded(&urn(1)))),
        3
    );
    let key = format!("moments:{}", urn(1));
    let view = get(&rig.app, &key).unwrap();
    assert_eq!(view["moments"][0]["counts"][0]["emoji"], "\u{1F525}");
    assert!(rig.library.react(&urn(1), 5, fire).await);
    let view = get(&rig.app, &key).unwrap();
    assert_eq!(view["moments"][0]["own"], fire);
    assert_eq!(view["moments"][0]["total"], 3);
}
