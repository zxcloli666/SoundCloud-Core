use crate::common;

use std::time::Duration;

use common::{
    Script, comment_json, encoded, get, hit_body, loaded, notices, ok, open, paged, playlist_urn,
    quiet, rig, rig_with, settle, status, timing, track_json, urn,
};
use sc_library::Timing;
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

fn rich_track(id: i64, title: &str, artist: &str, duration: u32, plays: u32) -> Value {
    let mut track = track_json(id);
    track["title"] = json!(title);
    track["user"]["username"] = json!(artist);
    track["duration"] = json!(duration);
    track["playback_count"] = json!(plays);
    track
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn playlist_add_uses_settings_place_and_arrange_and_dedupe_support_undo() {
    let t1 = rich_track(1, "Charlie", "Artist C", 300_000, 10);
    let t2 = rich_track(2, "Alpha", "Artist A", 100_000, 20);
    let t3 = rich_track(3, "Bravo", "Artist B", 200_000, 30);
    let mut dup = rich_track(4, "Bravo", "Beta", 100_000, 10);
    dup["title"] = json!("Alpha!");
    dup["user"]["username"] = json!("Artist A");
    let initial = vec![t1.clone(), t2.clone(), t3.clone(), dup.clone()];
    let deduped = vec![t1.clone(), t2.clone(), t3.clone()];
    let by_duration = vec![t2.clone(), dup.clone(), t3.clone(), t1.clone()];
    let by_plays = vec![t3.clone(), t2.clone(), t1.clone(), dup.clone()];
    let rig = rig(Script::default()
        .on(
            &tracks_page(1),
            [
                paged(initial.clone(), false, Value::Null),
                paged(deduped, false, Value::Null),
                paged(initial.clone(), false, Value::Null),
                paged(by_duration, false, Value::Null),
                paged(initial.clone(), false, Value::Null),
                paged(by_plays, false, Value::Null),
            ],
        )
        .on(
            &tracks_page(2),
            [paged(initial.clone(), false, Value::Null)],
        )
        .on(&format!("POST {}", tracks_path(1)), [ok("{}")])
        .on(&format!("POST {}", tracks_path(2)), [ok("{}")]))
    .await;
    rig.sign_in().await;
    rig.call(
        "settings.patch",
        json!({ "language": "ru", "playlist_place": "start" }),
    )
    .await;
    for id in [1, 2] {
        open(
            &rig,
            json!({ "list": "playlist_tracks", "urn": playlist_urn(id) }),
        )
        .await;
        loaded(&rig, &tracks_list(id), 4).await;
    }

    rig.call(
        "library.playlist_add",
        json!({ "playlist": playlist_urn(2), "track": urn(9) }),
    )
    .await;
    assert_eq!(
        hit_body(&rig, "POST", &tracks_path(2))[0],
        json!({ "order": [urn(9)] })
    );
    settle("playlist refetched after add", || {
        rig.writes("GET", &tracks_path(2)) >= 2
    })
    .await;
    assert_eq!(
        rig.items(&tracks_list(2)),
        [urn(9), urn(1), urn(2), urn(3), urn(4)]
    );

    let mut bus = rig.app.store().bus().subscribe();
    let prev = rig
        .call(
            "library.playlist_drop_copies",
            json!({ "playlist": playlist_urn(1), "indices": [3] }),
        )
        .await;
    assert_eq!(prev, json!([urn(1), urn(2), urn(3), urn(4)]));
    assert_eq!(rig.items(&tracks_list(1)), [urn(1), urn(2), urn(3)]);
    let emitted = notices(&mut bus);
    assert_eq!(emitted[0]["kind"], "playlist_dupes_removed");
    assert_eq!(emitted[0]["message"], "Дубли удалены");
    assert_eq!(emitted[0]["undo_label"], "Отменить");
    settle("refetched after drop copies", || {
        rig.writes("GET", &tracks_path(1)) >= 2
    })
    .await;

    let undone = rig
        .call("library.playlist_undo", json!({ "urn": playlist_urn(1) }))
        .await;
    assert_eq!(undone, json!(true));
    settle("refetched after undo drop", || {
        rig.writes("GET", &tracks_path(1)) >= 3
    })
    .await;
    assert_eq!(rig.items(&tracks_list(1)), [urn(1), urn(2), urn(3), urn(4)]);

    rig.call(
        "settings.set_playlist_sort",
        json!({ "urn": playlist_urn(1), "sort": "plays" }),
    )
    .await;
    let arranged_prev = rig
        .call(
            "library.playlist_arrange",
            json!({ "playlist": playlist_urn(1), "mode": "duration" }),
        )
        .await;
    assert_eq!(arranged_prev, json!([urn(1), urn(2), urn(3), urn(4)]));
    settle("refetched after arrange", || {
        rig.writes("GET", &tracks_path(1)) >= 4
    })
    .await;
    assert_eq!(rig.items(&tracks_list(1)), [urn(2), urn(4), urn(3), urn(1)]);
    assert_eq!(
        get(&rig.app, sc_settings::SLICE_KEY).unwrap()["playlist_sorts"],
        json!({})
    );
    let arranged_notices = notices(&mut bus);
    assert_eq!(arranged_notices[0]["kind"], "playlist_arranged");
    assert_eq!(arranged_notices[0]["message"], "Порядок треков изменён");

    let undone = rig
        .call("library.playlist_undo", json!({ "urn": playlist_urn(1) }))
        .await;
    assert_eq!(undone, json!(true));
    settle("refetched after undo arrange", || {
        rig.writes("GET", &tracks_path(1)) >= 5
    })
    .await;
    assert_eq!(rig.items(&tracks_list(1)), [urn(1), urn(2), urn(3), urn(4)]);

    rig.call(
        "settings.set_playlist_sort",
        json!({ "urn": playlist_urn(1), "sort": "plays" }),
    )
    .await;
    settle("sorted by plays before save", || {
        rig.items(&tracks_list(1)) == [urn(3), urn(2), urn(1), urn(4)]
    })
    .await;
    rig.call(
        "library.playlist_save_sort",
        json!({ "urn": playlist_urn(1) }),
    )
    .await;
    settle("refetched after save sort", || {
        rig.writes("GET", &tracks_path(1)) >= 6
    })
    .await;
    assert_eq!(rig.items(&tracks_list(1)), [urn(3), urn(2), urn(1), urn(4)]);
    assert_eq!(
        get(&rig.app, sc_settings::SLICE_KEY).unwrap()["playlist_sorts"],
        json!({})
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn comment_delete_hides_at_once_undoes_commits_and_restores_on_error() {
    let mut track = track_json(1);
    track["comment_count"] = json!(2);
    let c1 = format!("/comments/{}", encoded("soundcloud:comments:1"));
    let c2 = format!("/comments/{}", encoded("soundcloud:comments:2"));
    let rig = rig_with(
        Script::default()
            .on(
                &format!("GET /tracks/{}", encoded(&urn(1))),
                [ok(&track.to_string())],
            )
            .on(
                &format!("/tracks/{}/comments?limit=20&page=0", encoded(&urn(1))),
                [paged(
                    vec![
                        comment_json(1, Some(1000), "first"),
                        comment_json(2, Some(2000), "second"),
                    ],
                    false,
                    Value::Null,
                )],
            )
            .on(
                &format!("/tracks/{}/comments?limit=50&page=0", encoded(&urn(1))),
                [paged(
                    vec![
                        comment_json(1, Some(1000), "first"),
                        comment_json(2, Some(2000), "second"),
                    ],
                    false,
                    Value::Null,
                )],
            )
            .on(&format!("DELETE {c1}"), [ok("{}")])
            .on(&format!("DELETE {c2}"), [status(403, "mobile_not_linked")]),
        Timing {
            comment_delete_undo: Duration::from_secs(3),
            ..timing()
        },
        |_| {},
    )
    .await;
    rig.sign_in().await;
    let comments = format!("comments:{}", urn(1));
    let timed = format!("timed_comments:{}", urn(1));
    open(&rig, json!({ "list": "track", "urn": urn(1) })).await;
    open(&rig, json!({ "list": "comments", "urn": urn(1) })).await;
    open(&rig, json!({ "list": "timed_comments", "urn": urn(1) })).await;
    loaded(&rig, &comments, 2).await;
    loaded(&rig, &timed, 2).await;

    let mut bus = rig.app.store().bus().subscribe();
    let started = rig
        .call(
            "library.comment_delete",
            json!({ "track": urn(1), "comment": "soundcloud:comments:1" }),
        )
        .await;
    assert_eq!(started, json!(true));
    assert_eq!(rig.items(&comments), ["soundcloud:comments:2"]);
    assert_eq!(rig.items(&timed), ["soundcloud:comments:2"]);
    let emitted = notices(&mut bus);
    assert_eq!(emitted[0]["kind"], "comment_deleted");
    assert_eq!(emitted[0]["message"], "Deleted");
    assert_eq!(emitted[0]["undo_label"], "Undo");

    let undone = rig
        .call(
            "library.comment_undo_delete",
            json!({ "comment": "soundcloud:comments:1" }),
        )
        .await;
    assert_eq!(undone, json!(true));
    assert_eq!(
        rig.items(&comments),
        ["soundcloud:comments:1", "soundcloud:comments:2"]
    );
    assert_eq!(
        rig.items(&timed),
        ["soundcloud:comments:1", "soundcloud:comments:2"]
    );
    quiet(120).await;
    assert_eq!(rig.writes("DELETE", &c1), 0);

    rig.call(
        "library.comment_delete",
        json!({ "track": urn(1), "comment": "soundcloud:comments:1" }),
    )
    .await;
    settle("delete sent", || rig.writes("DELETE", &c1) == 1).await;
    settle("comment count decremented", || {
        rig.track(&urn(1))["comment_count"] == 1
    })
    .await;
    assert_eq!(rig.items(&comments), ["soundcloud:comments:2"]);
    assert_eq!(rig.items(&timed), ["soundcloud:comments:2"]);

    let mut fail_bus = rig.app.store().bus().subscribe();
    rig.call(
        "library.comment_delete",
        json!({ "track": urn(1), "comment": "soundcloud:comments:2" }),
    )
    .await;
    assert!(rig.items(&comments).is_empty());
    settle("failed delete restored", || {
        rig.writes("DELETE", &c2) == 1 && rig.items(&comments) == ["soundcloud:comments:2"]
    })
    .await;
    assert_eq!(rig.items(&timed), ["soundcloud:comments:2"]);
    assert!(
        notices(&mut fail_bus)
            .iter()
            .any(|notice| notice["kind"] == "link_needed" && notice["relink"] == false)
    );
}
