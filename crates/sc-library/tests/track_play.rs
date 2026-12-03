#![recursion_limit = "256"]

mod common;

use common::{Script, encoded, get, loaded, ok, open, rig, settle, track_json, urn};
use sc_library::{ClusterId, Library, ListKey};
use sc_model::Track;
use sc_player::{Player, QueueContext, QueueContextKind};
use serde_json::{Value, json};

fn track_path(id: i64) -> String {
    format!("/tracks/{}", encoded(&urn(id)))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn toggle_and_seek_track_respect_locked_tracks_and_resume_on_seek() {
    let mut open_track = track_json(50);
    open_track["duration"] = json!(240_000);
    let mut locked = track_json(51);
    locked["policy"] = json!("SNIP");
    locked["access"] = json!("preview");

    let rig = rig(Script::default()
        .on(
            &format!("GET {}", track_path(50)),
            [ok(&open_track.to_string())],
        )
        .on(
            &format!("GET {}", track_path(51)),
            [ok(&locked.to_string())],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "track", "urn": urn(50) })).await;
    open(&rig, json!({ "list": "track", "urn": urn(51) })).await;
    loaded(&rig, &format!("track:{}", urn(50)), 1).await;
    loaded(&rig, &format!("track:{}", urn(51)), 1).await;

    let library = rig.app.state::<Library>().clone();
    let player = rig.app.state::<Player>().clone();

    assert!(!library.toggle_track_play(&urn(51)));
    assert!(!library.seek_track(&urn(51), 15.0));
    assert!(player.current().is_none());

    assert!(library.seek_track(&urn(50), 42.0));
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(50)));
    assert_eq!(player.queue().tracks, vec![urn(50)]);

    assert!(library.toggle_track_play(&urn(50)));
    assert!(!player.now().playing);

    assert!(library.seek_track(&urn(50), 75.0));
    assert!(player.now().playing);

    assert!(library.toggle_track_play(&urn(50)));
    assert!(!player.now().playing);
    assert!(library.toggle_track_play(&urn(50)));
    assert!(player.now().playing);
}

fn similar_body() -> String {
    json!({
        "clusters": [
            {
                "id": "wave",
                "track_ids": [61, 62],
                "tracks": [track_json(61), track_json(62)]
            },
            {
                "id": "same_vibe",
                "track_ids": [63, 64],
                "tracks": [track_json(63), track_json(64)]
            },
            {
                "id": "featured_with",
                "track_ids": [65],
                "tracks": [track_json(65)],
                "neighbors": [
                    {
                        "artist_id": "art-65",
                        "artist_name": "Nova",
                        "avatar_url": null,
                        "track_id": 65
                    }
                ]
            },
            {
                "id": "fans_also",
                "track_ids": [66, 67],
                "tracks": [track_json(66), track_json(67)]
            }
        ]
    })
    .to_string()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn similar_wave_plays_toggles_after_refill_and_isolates_by_seed() {
    let similar_60 = format!("/recommendations/similar/{}", encoded(&urn(60)));
    let similar_80 = format!("/recommendations/similar/{}", encoded(&urn(80)));
    let body_60 = similar_body();
    let body_80 = json!({
        "clusters": [
            {
                "id": "wave",
                "track_ids": [81, 82],
                "tracks": [track_json(81), track_json(82)]
            }
        ]
    })
    .to_string();
    let artist_body = json!({
        "collection": [track_json(65), track_json(68), track_json(69)]
    })
    .to_string();

    let rig = rig(Script::default()
        .on(&similar_60, [ok(&body_60)])
        .on(&similar_80, [ok(&body_80)])
        .on(
            "/artists/art-65/tracks?role=primary&sort=popular&limit=60",
            [ok(&artist_body)],
        ))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "similarWave", "urn": urn(60) })).await;
    settle("similar wave 60 loaded", || {
        get(&rig.app, &format!("list:similar_wave:{}", urn(60)))
            .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
            .is_some_and(|items| items.len() == 2)
    })
    .await;

    let library = rig.app.state::<Library>().clone();
    let player = rig.app.state::<Player>().clone();
    let key = ListKey::SimilarWave { urn: urn(60) };

    assert!(library.play_similar_wave(&urn(60)).await);
    assert_eq!(player.queue().tracks, vec![urn(61), urn(62)]);
    assert_eq!(
        player.queue().context,
        Some(QueueContext {
            kind: QueueContextKind::Similar,
            id: Some(urn(60)),
        })
    );

    let refilled: Track = serde_json::from_value(track_json(79)).unwrap();
    player.add(vec![refilled], None);
    player.play_index(2);
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(79)));

    assert!(library.play_similar_wave(&urn(60)).await);
    assert!(!player.now().playing);
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(79)));
    assert!(library.play_similar_wave(&urn(60)).await);
    assert!(player.now().playing);

    assert!(library.play_similar_wave(&urn(80)).await);
    assert_eq!(player.queue().tracks, vec![urn(81), urn(82)]);
    assert_eq!(
        player.queue().context,
        Some(QueueContext {
            kind: QueueContextKind::Similar,
            id: Some(urn(80)),
        })
    );

    assert!(
        library
            .play_cluster(&key, ClusterId::SameVibe, &urn(64))
            .await
    );
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(64)));
    assert_eq!(player.queue().tracks, vec![urn(63), urn(64)]);

    assert!(
        library
            .play_cluster(&key, ClusterId::FansAlso, &urn(66))
            .await
    );
    assert_eq!(player.queue().tracks, vec![urn(66), urn(67)]);

    assert!(
        library
            .play_cluster(&key, ClusterId::FeaturedWith, &urn(65))
            .await
    );
    assert_eq!(player.current().map(|t| t.urn.clone()), Some(urn(65)));
    assert_eq!(player.queue().tracks, vec![urn(65), urn(68), urn(69)]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn clusters_wave_fallback_skips_neighbor_cards_when_wave_is_absent() {
    let similar_90 = format!("/recommendations/similar/{}", encoded(&urn(90)));
    let body = json!({
        "clusters": [
            {
                "id": "featured_with",
                "track_ids": [91],
                "tracks": [track_json(91)],
                "neighbors": [
                    {
                        "artist_id": "art-91",
                        "artist_name": "Echo",
                        "avatar_url": null,
                        "track_id": 91
                    }
                ]
            },
            {
                "id": "fans_also",
                "track_ids": [92, 93],
                "tracks": [track_json(92), track_json(93)]
            }
        ]
    })
    .to_string();

    let rig = rig(Script::default().on(&similar_90, [ok(&body)])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "similarWave", "urn": urn(90) })).await;
    settle("similar wave 90 fallback loaded", || {
        get(&rig.app, &format!("list:similar_wave:{}", urn(90)))
            .and_then(|v| v.get("items").and_then(Value::as_array).cloned())
            .is_some_and(|items| items == vec![json!(urn(92)), json!(urn(93))])
    })
    .await;

    let library = rig.app.state::<Library>().clone();
    let player = rig.app.state::<Player>().clone();
    assert!(library.play_similar_wave(&urn(90)).await);
    assert_eq!(player.queue().tracks, vec![urn(92), urn(93)]);
}
