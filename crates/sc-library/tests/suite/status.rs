use crate::common;

use common::{Script, encoded, get, notices, ok, rig, settle, status, urn};
use serde_json::{Value, json};

#[tokio::test]
async fn the_sync_status_polls_and_a_synced_write_wakes_it() {
    let busy = json!({
        "pendingCount": 2,
        "failedCount": 3,
        "delayedCount": 1,
        "retryInSec": 900,
        "deadCount": 1,
        "actions": [
            { "kind": "likes", "pendingCount": 1, "delayedCount": 1, "failedCount": 0, "deadCount": 0, "retryInSec": 900 },
            { "kind": "futureKind", "pendingCount": 1, "delayedCount": 0, "failedCount": 2, "deadCount": 1 }
        ],
        "playlistCreates": [{ "targetUrn": "soundcloud:playlists:1", "title": "new", "state": "queued" }]
    });
    let done = json!({ "pendingCount": 0, "playlistCreates": [] });
    let rig = rig(Script::default()
        .on("/me/sync", [ok(&busy.to_string()), ok(&done.to_string())])
        .on("POST /me/sync/retry", [status(403, "forbidden"), ok("{}")]))
    .await;
    rig.sign_in().await;
    let app = rig.app.clone();
    settle("dead", move || {
        get(&app, "library.sync").is_some_and(|view| view["phase"] == "dead")
    })
    .await;
    let sync = get(&rig.app, "library.sync").unwrap();
    assert_eq!(sync["failed_only"], 2);
    assert_eq!(sync["status"]["playlist_creates"][0]["state"], "queued");
    assert_eq!(sync["status"]["actions"][0]["kind"], "likes");
    assert_eq!(sync["status"]["actions"][0]["delayed_count"], 1);
    assert_eq!(sync["status"]["actions"][0]["retry_in_sec"], 900);
    assert_eq!(sync["status"]["actions"][1]["kind"], "other");
    assert!(rig.library.like(&urn(1), true).await);
    let app = rig.app.clone();
    settle("synced", move || {
        get(&app, "library.sync").is_some_and(|view| view["phase"] == "synced")
    })
    .await;
    let mut bus = rig.app.store().bus().subscribe();
    assert!(!rig.library.sync_retry(None).await);
    assert_eq!(
        notices(&mut bus),
        vec![json!({ "kind": "sync_retry_failed" })]
    );
    assert!(
        rig.library
            .sync_retry(Some("soundcloud:playlists:1".into()))
            .await
    );
    assert_eq!(get(&rig.app, "library.sync").unwrap()["cooling"], true);
    let bodies: Vec<Value> = rig
        .server
        .hits()
        .iter()
        .filter(|hit| hit.path == "/me/sync/retry")
        .map(|hit| serde_json::from_str(&hit.body).unwrap())
        .collect();
    assert_eq!(
        bodies,
        vec![json!({}), json!({ "targetUrn": "soundcloud:playlists:1" })]
    );
    assert_eq!(
        rig.writes("POST", &format!("/likes/tracks/{}", encoded(&urn(1)))),
        1
    );
}

#[tokio::test]
async fn signing_out_clears_the_session_state() {
    let rig =
        rig(Script::default().on("/dislikes/ids", [ok(r#"{"urns":["soundcloud:tracks:5"]}"#)]))
            .await;
    rig.sign_in().await;
    let app = rig.app.clone();
    settle("dislikes loaded", move || {
        get(&app, "library.counts").is_some_and(|counts| counts["disliked"] == 1)
    })
    .await;
    assert_eq!(rig.reaction("soundcloud:tracks:5")["disliked"], true);
    rig.auth.logout().await;
    let app = rig.app.clone();
    settle("cleared", move || {
        get(&app, "library.counts").is_some_and(|counts| counts["disliked"] == 0)
    })
    .await;
    assert_eq!(rig.reaction("soundcloud:tracks:5"), Value::Null);
    assert!(get(&rig.app, &format!("user:{}", common::ME)).is_none());
}

#[tokio::test]
async fn the_typescript_names_every_family_slice_and_method() {
    let rig = rig(Script::default()).await;
    let ts = rig.app.typescript();
    for name in [
        "list:",
        "track:",
        "user:",
        "playlist:",
        "history:",
        "user_extra:",
        "reaction:",
        "comment_like:",
        "moments:",
        "library.counts",
        "library.owned",
        "Owned",
        "library.blocked",
        "library.sync",
        "library.notice",
        "library.open",
        "library.play",
        "library.like",
        "library.dislike",
        "library.undo_dislike",
        "library.order",
        "library.react",
        "library.block",
        "library.sync_retry",
        "ListView",
        "ListKey",
        "Reaction",
        "DislikeUndo",
        "BlockedArtist",
        "SyncView",
        "SyncActionKind",
        "SyncActionBucket",
        "failed_only",
        "upload_cancelled",
        "LibraryNotice",
        "loading_more",
        "sc_user_ids",
        "pending_count",
        "eta_seconds",
        "value_urn",
        "superlike_limit",
        "comment:",
        "rating:",
        "cover_change:",
        "upload:",
        "library.uploads",
        "library.export",
        "library.playlist_create",
        "library.playlist_add",
        "library.playlist_order",
        "library.playlist_arrange",
        "library.playlist_save_sort",
        "library.playlist_undo",
        "library.playlist_duplicates",
        "library.track_details",
        "library.comment_post",
        "library.comment_delete",
        "library.comment_undo_delete",
        "LibraryArrangeMode",
        "playlist_arranged",
        "playlist_dupes_removed",
        "comment_deleted",
        "releases_ready",
        "open_label",
        "library.releases",
        "library.releases_open",
        "undo_label",
        "duration_ms",
        "library.aura_set",
        "library.cover_send",
        "library.upload_start",
        "library.upload_audio_pick",
        "library.upload_artwork_pick",
        "library.upload_draft",
        "library.export_pick",
        "library.save_track_pick",
        "library.save_cover_pick",
        "UploadDraft",
        "PageData",
        "CoverChange",
        "Upload",
        "CollectionExport",
        "TrackRating",
        "DuplicateGroup",
        "sc_accounts",
        "release_year",
        "source_sc_user_id",
        "sc_playlist_urn",
        "kind_share",
        "peak_hour",
        "listened_ms",
        "track_urn",
        "same_track",
        "has_file",
        "export_finished",
        "library.export_reveal",
        "playlist_renamed",
        "delivery",
        "library.type",
        "library.home_station",
        "library.home",
        "HomeState",
        "SearchBox",
        "library.search_remember",
        "library.search_prefs",
        "library.resolve",
        "library.filter",
        "library.play_cluster",
        "library.play_featured",
        "library.random",
        "library.genre_aura",
        "library.genres",
        "library.releases",
        "library.search",
        "catalog_artist:",
        "catalog_album:",
        "SearchState",
        "CatalogArtist",
        "CatalogAlbum",
        "ClusterId",
        "WaveTrouble",
        "Announcement",
        "GenreAura",
        "Trouble",
        "monthly_listeners",
        "total_duration_ms",
        "fresh_window_days",
        "unique_listeners",
        "prev_rank",
        "capped_plays",
        "computed_at",
        "artist_name",
        "track_urn",
        "all_liked",
        "sc_busy",
        "for_you",
        "search_tracks",
        "discover_artists",
        "capped",
        "TrackEntity",
        "TrackDisplay",
        "artist_names",
        "artist_line",
        "from_title_split",
    ] {
        assert!(ts.contains(name), "missing {name}");
    }
    for name in [
        "loadingMore",
        "scUserIds",
        "pendingCount",
        "etaSeconds",
        "valueUrn",
        "playlistCreates",
        "kindShare",
        "peakHour",
        "listenedMs",
        "sameTrack",
        "hasFile",
        "firstPath",
        "artistName",
        "sameVibe",
        "undoLabel",
        " durationMs:",
        "artistLine",
        "fromTitleSplit",
    ] {
        assert!(!ts.contains(name), "camelCase {name}");
    }
    if let Ok(dir) = std::env::var("SC_TS_OUT") {
        let path = rig.app.write_typescript(dir.as_ref()).unwrap();
        println!("wrote {}", path.display());
    }
}
