use crate::common;

use common::{
    Script, encoded, get, loaded, ok, open, paged, playlist_json, playlist_urn, rig, settle,
    track_json, urn,
};
use sc_cache::{ExportEffects, ExportFormat};
use sc_library::{ArtistRole, Library, ListKey, TracksSort};
use serde_json::{Value, json};

fn tagged_track(id: i64, title: &str, genre: &str) -> Value {
    let mut track = track_json(id);
    track["title"] = json!(title);
    track["genre"] = json!(genre);
    track
}

#[tokio::test]
async fn artist_tracks_and_covers_paginate_across_multiple_pages() {
    let p0 = paged(vec![track_json(1), track_json(2)], true, Value::Null);
    let p1 = paged(vec![track_json(3)], false, Value::Null);
    let c0 = paged(vec![track_json(10)], true, Value::Null);
    let c1 = paged(vec![track_json(11)], false, Value::Null);
    let script = Script::default()
        .on("/artists/art-1/tracks", [p0, p1])
        .on("/artists/art-1/covers", [c0, c1]);
    let rig = rig(script).await;
    rig.sign_in().await;

    let tracks_key = ListKey::ArtistTracks {
        id: "art-1".into(),
        role: ArtistRole::Primary,
        sort: TracksSort::Popular,
    };
    let lib = rig.app.state::<Library>().clone();
    lib.open(tracks_key.clone());
    settle("artist tracks page 0", || {
        get(&rig.app, &tracks_key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 2) && v["more"] == true
        })
    })
    .await;

    lib.more(&tracks_key);
    settle("artist tracks page 1", || {
        get(&rig.app, &tracks_key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 3) && v["more"] == false
        })
    })
    .await;

    let hits: Vec<String> = rig
        .server
        .hits()
        .into_iter()
        .map(|h| h.path)
        .filter(|p| p.starts_with("/artists/art-1/tracks"))
        .collect();
    assert!(
        hits.iter()
            .any(|p| p.contains("page=0") && p.contains("role=primary"))
    );
    assert!(
        hits.iter()
            .any(|p| p.contains("page=1") && p.contains("sort=popular"))
    );

    let covers_key = ListKey::ArtistCovers { id: "art-1".into() };
    lib.open(covers_key.clone());
    settle("covers page 0", || {
        get(&rig.app, &covers_key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 1) && v["more"] == true
        })
    })
    .await;
    lib.more(&covers_key);
    settle("covers page 1", || {
        get(&rig.app, &covers_key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 2) && v["more"] == false
        })
    })
    .await;
}

#[tokio::test]
async fn all_liked_seeds_marks_for_later_pages_and_shuffle_spans_all_pages() {
    let sync = json!({ "status": "ready", "last_completed_at": "2026-12-30T00:00:00Z" });
    let page0 = paged(vec![track_json(1), track_json(2)], true, sync.clone());
    let page1 = paged(vec![track_json(3), track_json(4)], false, sync.clone());
    let script = Script::default().on("/me/likes/tracks", [page0.clone(), page0, page1]);
    let rig = rig(script).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    lib.open(ListKey::Likes);
    loaded(&rig, "likes", 2).await;
    assert!(lib.reaction(&urn(1)).liked);
    assert!(!lib.reaction(&urn(4)).liked);

    assert!(lib.play(&ListKey::Likes, None, true).await);
    assert!(lib.reaction(&urn(3)).liked);
    assert!(lib.reaction(&urn(4)).liked);
    let queue = get(&rig.app, "player.queue").unwrap();
    let queued = queue["tracks"].as_array().unwrap();
    assert_eq!(queued.len(), 4);
}

#[tokio::test]
async fn shuffle_likes_from_offline_cache_before_open_seeds_marks() {
    let cached_tracks: Vec<sc_model::Track> = [51, 52, 53]
        .into_iter()
        .map(|id| serde_json::from_value(track_json(id)).unwrap())
        .collect();
    let rig = rig(Script::default()).await;
    rig.cache.offline_remember_liked(cached_tracks, true, false);
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    assert!(!lib.reaction(&urn(52)).liked);
    assert!(lib.play(&ListKey::Likes, None, true).await);
    assert!(lib.reaction(&urn(51)).liked);
    assert!(lib.reaction(&urn(52)).liked);
    assert!(lib.reaction(&urn(53)).liked);
}

#[tokio::test]
async fn bulk_add_tracks_to_playlist_batches_into_one_request() {
    let pl_urn = playlist_urn(77);
    let tracks_path = format!("/playlists/{}/tracks", encoded(&pl_urn));
    let existing = paged(vec![track_json(1)], false, Value::Null);
    let script = Script::default().on(&tracks_path, [existing, ok("{}")]).on(
        "/me/playlists",
        [paged(vec![playlist_json(77)], false, Value::Null)],
    );
    let rig = rig(script).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    let key = ListKey::PlaylistTracks {
        urn: pl_urn.clone(),
    };
    lib.open(key.clone());
    settle("playlist loaded", || lib.filter(&key, "").len() == 1).await;

    let added: usize = serde_json::from_value(
        rig.call(
            "library.playlist_add_many",
            json!({
                "playlist": pl_urn,
                "tracks": [urn(1), urn(2), urn(3), urn(2)],
                "place": "end"
            }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(added, 2);
    assert_eq!(lib.filter(&key, ""), vec![urn(1), urn(2), urn(3)]);

    let post = rig
        .server
        .hits()
        .into_iter()
        .find(|h| h.method == "POST" && h.path == tracks_path)
        .unwrap();
    let body: Value = serde_json::from_str(&post.body).unwrap();
    assert_eq!(body, json!({ "order": [urn(1), urn(2), urn(3)] }));
}

#[tokio::test]
async fn multi_genre_or_filter_and_genre_listing_work() {
    let likes = json!({
        "collection": [
            tagged_track(1, "Alpha", "Synthwave"),
            tagged_track(2, "Beta", "Dubstep"),
            tagged_track(3, "Gamma", "Ambient"),
            tagged_track(4, "Delta", "synthwave"),
        ],
        "has_more": false
    });
    let script = Script::default().on("/me/likes/tracks", [ok(&likes.to_string())]);
    let rig = rig(script).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    lib.open(ListKey::Likes);
    loaded(&rig, "likes", 4).await;

    let out: Vec<String> = serde_json::from_value(
        rig.call(
            "library.filter",
            json!({
                "key": { "list": "likes" },
                "q": "",
                "genres": ["Synthwave", "Ambient"]
            }),
        )
        .await,
    )
    .unwrap();
    assert_eq!(out, vec![urn(1), urn(3), urn(4)]);

    let genres: Vec<(String, usize)> = serde_json::from_value(
        rig.call("library.list_genres", json!({ "key": { "list": "likes" } }))
            .await,
    )
    .unwrap();
    assert_eq!(genres[0].1, 2);
    assert_eq!(genres.len(), 3);
}

#[tokio::test]
async fn catalog_album_like_persists_in_settings() {
    let rig = rig(Script::default()).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    assert!(!lib.is_catalog_album_liked("mb-album-42"));
    let ok_on: bool = serde_json::from_value(
        rig.call(
            "library.like_catalog_album",
            json!({ "urn": "mb-album-42", "on": true }),
        )
        .await,
    )
    .unwrap();
    assert!(ok_on);
    assert!(lib.is_catalog_album_liked("mb-album-42"));
    assert_eq!(lib.liked_catalog_albums(), vec!["mb-album-42"]);

    rig.call(
        "library.like_catalog_album",
        json!({ "urn": "mb-album-42", "on": false }),
    )
    .await;
    assert!(!lib.is_catalog_album_liked("mb-album-42"));
    assert!(lib.liked_catalog_albums().is_empty());
}

#[tokio::test]
async fn search_playlists_paginates_across_pages() {
    let p0 = paged(
        vec![playlist_json(10), playlist_json(11)],
        true,
        Value::Null,
    );
    let p1 = paged(vec![playlist_json(12)], false, Value::Null);
    let script = Script::default().on("/search/db/playlists", [p0, p1]);
    let rig = rig(script).await;
    rig.sign_in().await;

    let key = ListKey::SearchPlaylists {
        q: "night".into(),
        user: None,
    };
    let lib = rig.app.state::<Library>().clone();
    lib.open(key.clone());
    settle("search playlists page 0", || {
        get(&rig.app, &key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 2) && v["more"] == true
        })
    })
    .await;

    lib.more(&key);
    settle("search playlists page 1", || {
        get(&rig.app, &key.family_key()).is_some_and(|v| {
            v["items"].as_array().is_some_and(|a| a.len() == 3) && v["more"] == false
        })
    })
    .await;
}

#[tokio::test]
async fn likes_hydrate_from_offline_index_immediately_and_reconcile() {
    let cached_tracks: Vec<sc_model::Track> = [101, 102]
        .into_iter()
        .map(|id| serde_json::from_value(track_json(id)).unwrap())
        .collect();
    let fresh = paged(vec![track_json(201), track_json(101)], false, Value::Null)
        .after(std::time::Duration::from_millis(250));
    let script = Script::default().on("/me/likes/tracks", [fresh]);
    let rig = rig(script).await;
    rig.cache.offline_remember_liked(cached_tracks, true, false);
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    lib.open(ListKey::Likes);

    let immediate = get(&rig.app, "list:likes").unwrap();
    assert_eq!(immediate["items"], json!([urn(101), urn(102)]));
    assert_eq!(immediate["loading"], false);
    assert!(lib.reaction(&urn(101)).liked);
    assert!(lib.reaction(&urn(102)).liked);

    settle("likes reconciled with network", || {
        get(&rig.app, "list:likes").is_some_and(|v| v["items"] == json!([urn(201), urn(101)]))
    })
    .await;
}

#[tokio::test]
async fn toggling_no_remixes_refetches_home_wave_with_query_param() {
    let wave1: Vec<Value> = [1, 2].into_iter().map(track_json).collect();
    let wave2: Vec<Value> = [3, 4].into_iter().map(track_json).collect();
    let c1 = json!({ "clusters": [{ "id": "wave", "track_ids": ["1", "2"], "tracks": wave1, "cursor": "w1" }] });
    let c2 = json!({ "clusters": [{ "id": "wave", "track_ids": ["3", "4"], "tracks": wave2, "cursor": "w2" }] });
    let script = Script::default().on(
        "/recommendations",
        [ok(&c1.to_string()), ok(&c2.to_string())],
    );
    let rig = rig(script).await;
    rig.sign_in().await;

    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 2).await;
    rig.call("settings.patch", json!({ "soundwave_no_remixes": true }))
        .await;
    let server = &rig.server;
    settle("no_remixes refetch", || {
        server
            .hits()
            .iter()
            .any(|hit| hit.path.contains("no_remixes=true"))
    })
    .await;
}

#[tokio::test]
async fn wave_constructor_settings_refetch_home_wave_with_query_params() {
    let wave1: Vec<Value> = [1, 2].into_iter().map(track_json).collect();
    let wave2: Vec<Value> = [3, 4].into_iter().map(track_json).collect();
    let c1 = json!({ "clusters": [{ "id": "wave", "track_ids": ["1", "2"], "tracks": wave1, "cursor": "w1" }] });
    let c2 = json!({ "clusters": [{ "id": "wave", "track_ids": ["3", "4"], "tracks": wave2, "cursor": "w2" }] });
    let script = Script::default().on(
        "/recommendations",
        [ok(&c1.to_string()), ok(&c2.to_string())],
    );
    let rig = rig(script).await;
    rig.sign_in().await;

    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 2).await;

    rig.call(
        "settings.patch",
        json!({
            "soundwave_discovery": 0.8,
            "soundwave_popularity": 0.25,
            "soundwave_versions": "originals",
            "soundwave_anchor": "custom",
            "soundwave_seed_tracks": [{ "id": "t1", "title": "Track 1" }],
            "soundwave_seed_artists": [{ "id": "a1", "title": "Artist 1" }]
        }),
    )
    .await;

    let server = &rig.server;
    settle("constructor refetch", || {
        server.hits().iter().any(|hit| {
            hit.path.contains("discovery=0.80")
                && hit.path.contains("popularity=0.25")
                && hit.path.contains("versions=originals")
                && hit.path.contains("no_remixes=true")
                && hit.path.contains("anchor=custom")
                && hit.path.contains("seed_tracks=t1")
                && hit.path.contains("seed_artists=a1")
        })
    })
    .await;
}

#[tokio::test]
async fn wave_v2_settings_refetch_home_wave_with_extended_query_params() {
    let wave1: Vec<Value> = [1, 2].into_iter().map(track_json).collect();
    let wave2: Vec<Value> = [3, 4].into_iter().map(track_json).collect();
    let c1 = json!({ "clusters": [{ "id": "wave", "track_ids": ["1", "2"], "tracks": wave1, "cursor": "w1" }] });
    let c2 = json!({ "clusters": [{ "id": "wave", "track_ids": ["3", "4"], "tracks": wave2, "cursor": "w2" }] });
    let script = Script::default().on(
        "/recommendations",
        [ok(&c1.to_string()), ok(&c2.to_string())],
    );
    let rig = rig(script).await;
    rig.sign_in().await;

    open(&rig, json!({ "list": "home_wave" })).await;
    loaded(&rig, "home_wave", 2).await;

    rig.call(
        "settings.patch",
        json!({
            "soundwave_vibe": "midnight synth",
            "soundwave_energy": 0.85,
            "soundwave_mood": 0.3,
            "soundwave_focus": 0.9,
            "soundwave_source_balance": 0.2,
            "soundwave_era": "classic",
            "soundwave_duration": "long",
            "soundwave_vocals": "vocal",
            "soundwave_exclude_genres": ["metal"],
            "soundwave_exclude_languages": ["de"],
            "soundwave_avoid_tracks": [{ "id": "t9", "title": "Avoid Track" }],
            "soundwave_avoid_artists": [{ "id": "a9", "title": "Avoid Artist" }],
            "soundwave_cluster": 1
        }),
    )
    .await;

    let server = &rig.server;
    settle("v2 constructor refetch", || {
        server.hits().iter().any(|hit| {
            hit.path.contains("vibe=midnight+synth")
                && hit.path.contains("energy=0.85")
                && hit.path.contains("mood=0.30")
                && hit.path.contains("focus=0.90")
                && hit.path.contains("source_balance=0.20")
                && hit.path.contains("era=classic")
                && hit.path.contains("duration=long")
                && hit.path.contains("vocals=vocal")
                && hit.path.contains("exclude_genres=metal")
                && hit.path.contains("exclude_languages=de")
                && hit.path.contains("avoid_tracks=t9")
                && hit.path.contains("avoid_artists=a9")
                && hit.path.contains("cluster=1")
        })
    })
    .await;
}

#[tokio::test]
async fn cover_send_applies_immediate_artwork_url_when_returned() {
    let pl_urn = playlist_urn(9);
    let artwork_path = format!("/playlists/{}/artwork", encoded(&pl_urn));
    let script = Script::default()
        .on(
            "/me/playlists",
            [paged(vec![playlist_json(9)], false, Value::Null)],
        )
        .on(
            &artwork_path,
            [ok(r#"{"artwork_url":"https://cdn.example/new-cover.jpg"}"#)],
        );
    let rig = rig(script).await;
    rig.sign_in().await;

    open(&rig, json!({ "list": "my_playlists" })).await;
    loaded(&rig, "my_playlists", 1).await;

    rig.call(
        "library.cover_send",
        json!({ "playlist": pl_urn, "image": "data:image/png;base64,AA==" }),
    )
    .await;
    assert_eq!(
        get(&rig.app, &format!("playlist:{pl_urn}")).unwrap()["artwork_url"],
        "https://cdn.example/new-cover.jpg"
    );
}

#[test]
fn export_effects_normalizes_and_detects_identity() {
    assert_eq!(
        ExportEffects {
            rate: 1.0,
            pitch: 0.0,
        }
        .normalized(),
        None
    );
    assert_eq!(
        ExportEffects {
            rate: 1.25,
            pitch: -2.0,
        }
        .normalized(),
        Some(ExportEffects {
            rate: 1.25,
            pitch: -2.0,
        })
    );
    assert_eq!(ExportFormat::Mp3.extension(), "mp3");
}
