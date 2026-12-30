use crate::common;

use common::{Rig, Script, get, hit_body, ok, rig, settle, track_json, urn};
use serde_json::{Value, json};

fn hits(rig: &Rig, start: &str) -> usize {
    rig.server
        .hits()
        .iter()
        .filter(|hit| hit.path.starts_with(start))
        .count()
}

#[tokio::test]
async fn play_station_loads_home_wave_from_cold_start_and_plays_chosen_cluster() {
    let wave: Vec<Value> = (1..=5).map(track_json).collect();
    let clusters = json!({ "clusters": [
        { "id": "wave", "track_ids": ["1", "2", "3", "4", "5"], "tracks": wave, "cursor": "w1" },
        { "id": "fresh_drops", "track_ids": ["6", "7"], "tracks": [track_json(6), track_json(7)] },
    ]});
    let script = Script::default()
        .on("/recommendations", [ok(&clusters.to_string())])
        .on("POST /recommendations/feedback", [ok("{}")]);
    let rig = rig(script).await;

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "fresh_drops" }))
            .await,
        false
    );
    assert_eq!(hits(&rig, "/recommendations"), 0);

    rig.sign_in().await;
    assert_eq!(
        rig.call("library.play_station", json!({ "station": "fresh_drops" }))
            .await,
        true
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(6), urn(7)]));
    assert_eq!(
        get(&rig.app, "library.home").unwrap(),
        json!({ "station": "fresh_drops", "active": "fresh_drops" })
    );
    let server = &rig.server;
    settle("station click feedback", || {
        server.count("/recommendations/feedback") > 0
    })
    .await;
    let click = hit_body(&rig, "POST", "/recommendations/feedback");
    assert_eq!(
        click[0],
        json!({ "clusterId": "fresh_drops", "type": "click" })
    );

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "deep_cuts" }))
            .await,
        false
    );

    assert_eq!(
        rig.call("library.play_station", json!({ "station": "wave" }))
            .await,
        true
    );
    let wave_queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(wave_queue["context"]["kind"], "wave");
    assert_eq!(wave_queue["tracks"][0], urn(1));
    assert_eq!(get(&rig.app, "library.home").unwrap()["station"], "wave");
}

fn tagged_track(id: i64, field: &str, value: &str) -> Value {
    let mut track = track_json(id);
    track[field] = json!(value);
    track
}

#[tokio::test]
async fn neighbor_artist_clusters_and_artist_cards_play_only_that_artist_with_flagged_tracks() {
    let clusters = json!({ "clusters": [
        {
            "id": "adjacent",
            "track_ids": ["10", "20"],
            "tracks": [track_json(10), track_json(20)],
            "neighbors": [
                { "artist_id": "31", "artist_name": "Solo", "track_id": "10" },
                { "artist_id": "32", "artist_name": "Other", "track_id": "20" }
            ]
        },
        {
            "id": "top_artists",
            "track_ids": ["20"],
            "tracks": [track_json(20)],
            "neighbors": [
                { "artist_id": "32", "artist_name": "Other", "track_id": "20" }
            ]
        },
        {
            "id": "same_vibe",
            "track_ids": ["40", "41"],
            "tracks": [tagged_track(40, "access", "preview"), track_json(41)]
        }
    ]});
    let artist_31 = json!({ "collection": [
        track_json(10),
        tagged_track(11, "access", "preview"),
        tagged_track(12, "policy", "SNIP"),
        track_json(13)
    ]});
    let artist_32 = json!({ "collection": [
        track_json(21),
        track_json(20)
    ]});
    let artist_33 = json!({ "collection": [
        tagged_track(30, "access", "preview")
    ]});
    let script = Script::default()
        .on("/recommendations", [ok(&clusters.to_string())])
        .on(
            "POST /recommendations/feedback",
            [ok("{}"), ok("{}"), ok("{}")],
        )
        .on(
            "/artists/31/tracks?role=primary&sort=popular&limit=60",
            [ok(&artist_31.to_string())],
        )
        .on(
            "/artists/32/tracks?role=primary&sort=popular&limit=60",
            [ok(&artist_32.to_string())],
        )
        .on(
            "/artists/33/tracks?role=primary&sort=popular&limit=60",
            [ok(&artist_33.to_string())],
        );
    let rig = rig(script).await;
    rig.sign_in().await;
    rig.library.open(sc_library::ListKey::HomeWave);
    settle("clusters loaded", || {
        get(&rig.app, "list:home_wave").and_then(|v| v["page"]["clusters"].as_array().map(Vec::len))
            == Some(3)
    })
    .await;

    assert!(
        rig.library
            .play_cluster(
                &sc_library::ListKey::HomeWave,
                sc_library::ClusterId::Adjacent,
                &urn(10)
            )
            .await
    );
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(10), urn(11), urn(12), urn(13)]));
    assert_eq!(q["index"], 0);
    assert!(q["context"].is_null());

    assert!(
        rig.library
            .play_cluster(
                &sc_library::ListKey::HomeWave,
                sc_library::ClusterId::TopArtists,
                &urn(20)
            )
            .await
    );
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(20), urn(21)]));
    assert_eq!(q["index"], 0);
    assert!(q["context"].is_null());

    assert!(rig.library.play_artist("33", None).await);
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(30)]));

    assert!(
        rig.library
            .play_cluster(
                &sc_library::ListKey::HomeWave,
                sc_library::ClusterId::SameVibe,
                &urn(40)
            )
            .await
    );
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(40), urn(41)]));
    assert!(
        rig.library
            .play_cluster(
                &sc_library::ListKey::HomeWave,
                sc_library::ClusterId::SameVibe,
                &urn(41)
            )
            .await
    );
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(40), urn(41)]));
    assert_eq!(q["index"], 1);
}

#[tokio::test]
async fn history_shelf_and_likes_play_in_ui_order_with_flagged_tracks() {
    let entry = |id: &str, track: i64| {
        json!({
            "id": id,
            "trackUrn": urn(track),
            "title": format!("track {track}"),
            "artistName": format!("artist {track}"),
            "duration": 180000,
            "playedAt": "2026-12-03T01:00:00Z",
        })
    };
    let history = json!({
        "collection": [entry("h1", 1), entry("h2", 1), entry("h3", 2)],
        "total": 3,
    });
    let likes = json!({
        "collection": [
            track_json(5),
            tagged_track(6, "access", "preview"),
            tagged_track(7, "policy", "SNIP"),
            track_json(8)
        ],
        "has_more": false,
    });
    let script = Script::default()
        .on("/history?limit=50&offset=0", [ok(&history.to_string())])
        .on(
            "/me/likes/tracks?limit=200&page=0",
            [ok(&likes.to_string())],
        );
    let rig = rig(script).await;
    rig.sign_in().await;

    assert!(rig.library.play_history_shelf(&urn(2)).await);
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(1), urn(2)]));
    assert_eq!(q["index"], 1);
    assert!(q["context"].is_null());

    assert!(
        rig.library
            .play(&sc_library::ListKey::Likes, Some(&urn(8)), false)
            .await
    );
    let q = get(&rig.app, "player.queue").unwrap();
    assert_eq!(q["tracks"], json!([urn(5), urn(6), urn(7), urn(8)]));
    assert_eq!(q["index"], 3);
}

mod refresh;
