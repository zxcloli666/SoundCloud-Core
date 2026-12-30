use crate::common;

use common::{ME, Script, encoded, get, loaded, ok, rig, settle, status};
use sc_library::{ArtistRole, ListKey, TracksSort};
use sc_player::QueueContextKind;
use serde_json::json;

fn user_json(id: u64, followers: u32) -> String {
    json!({
        "id": id,
        "urn": format!("soundcloud:users:{id}"),
        "username": format!("user-{id}"),
        "followers_count": followers,
        "followings_count": 12,
        "track_count": 5,
    })
    .to_string()
}

fn dated_track(id: u64, year: Option<u32>, date: Option<&str>, wanted: bool) -> serde_json::Value {
    let mut enr = json!({
        "release_year": year,
        "release_date": date,
    });
    if wanted {
        enr["availability"] = json!("wanted");
    }
    json!({
        "id": id,
        "urn": format!("soundcloud:tracks:{id}"),
        "title": format!("Track {id}"),
        "duration": 180_000,
        "user": { "id": 11, "urn": "soundcloud:users:11", "username": "Kavinsky" },
        "enrichment": enr,
    })
}

#[tokio::test]
async fn follow_survives_stale_refetch_and_rolls_back_on_rate_limit() {
    let target = "soundcloud:users:42";
    let user_path = format!("/users/{}", encoded(target));
    let follow_path = format!("/me/followings/{}", encoded(target));
    let rig = rig(Script::default()
        .on(
            &format!("GET {user_path}"),
            [ok(&user_json(42, 100)), ok(&user_json(42, 100))],
        )
        .on(&format!("PUT {follow_path}"), [ok("{}")])
        .on(
            &format!("DELETE {follow_path}"),
            [status(429, r#"{"error":"Rate Limit Exceeded"}"#)],
        ))
    .await;
    rig.sign_in().await;
    let key = ListKey::User {
        urn: target.to_owned(),
    };
    let id = rig.library.open(key.clone());
    loaded(&rig, id.trim_start_matches("list:"), 1).await;

    assert!(rig.library.follow(target, true).await);
    assert_eq!(rig.reaction(target)["followed"], true);
    let after_follow = rig.app.store().get(&format!("user:{target}")).unwrap();
    assert_eq!(after_follow.value["followers_count"], 101);

    let before = rig.writes("GET", &user_path);
    rig.library.refresh(&key);
    settle("stale user refetch landed", || {
        rig.writes("GET", &user_path) > before
            && get(&rig.app, &id).is_some_and(|view| view["fetching"] == false)
    })
    .await;
    let after_stale = rig.app.store().get(&format!("user:{target}")).unwrap();
    assert_eq!(after_stale.value["followers_count"], 101);
    assert_eq!(rig.reaction(target)["followed"], true);

    assert!(!rig.library.follow(target, false).await);
    assert_eq!(rig.reaction(target)["followed"], true);
    let after_rollback = rig.app.store().get(&format!("user:{target}")).unwrap();
    assert_eq!(after_rollback.value["followers_count"], 101);
}

#[tokio::test]
async fn follow_refuses_signed_out_and_self() {
    let rig = rig(Script::default()).await;
    assert!(!rig.library.follow("soundcloud:users:42", true).await);
    assert_eq!(rig.reaction("soundcloud:users:42"), serde_json::Value::Null);

    rig.sign_in().await;
    assert!(!rig.library.follow(ME, true).await);
    assert_eq!(rig.reaction(ME), serde_json::Value::Null);
}

#[tokio::test]
async fn artist_wave_plays_only_wave_cluster_and_toggles() {
    let tracks = json!({
        "clusters": [
            {
                "id": "wave",
                "track_ids": [101, 102],
                "tracks": [
                    dated_track(101, Some(2013), Some("2013-02-25"), false),
                    dated_track(102, Some(2013), Some("2013-02-25"), false),
                ],
                "neighbors": [],
                "cursor": "next-1"
            },
            {
                "id": "essence",
                "track_ids": [201],
                "tracks": [
                    dated_track(201, Some(2010), Some("2010-04-02"), false),
                ],
                "neighbors": [],
                "cursor": null
            }
        ]
    })
    .to_string();
    let rig = rig(Script::default().on("/recommendations/artist/11", [ok(&tracks)])).await;
    rig.sign_in().await;
    let key = ListKey::ArtistWave { id: "11".into() };
    let id = rig.library.open(key);
    loaded(&rig, id.trim_start_matches("list:"), 2).await;

    assert!(rig.library.play_artist_wave("11").await);
    let queue = rig.player.queue();
    assert_eq!(
        queue.tracks,
        vec!["soundcloud:tracks:101", "soundcloud:tracks:102"]
    );
    assert_eq!(
        queue.context.as_ref().map(|c| (c.kind, c.id.as_deref())),
        Some((QueueContextKind::ArtistWave, Some("11")))
    );
    assert!(rig.player.now().playing);

    assert!(rig.library.play_artist_wave("11").await);
    assert!(!rig.player.now().playing);

    assert!(rig.library.play_artist_wave("11").await);
    assert!(rig.player.now().playing);
}

#[tokio::test]
async fn artist_years_play_orders_by_year_and_skips_wanted() {
    let page = json!({
        "collection": [
            dated_track(1, Some(2020), Some("2020-05-01"), false),
            dated_track(2, Some(2024), Some("2024-09-10"), false),
            dated_track(3, Some(2024), Some("2024-11-01"), true),
            dated_track(4, None, None, false),
            dated_track(5, Some(2024), Some("2024-02-15"), false),
        ]
    })
    .to_string();
    let rig = rig(Script::default().on(
        "/artists/11/tracks?limit=200&page=0&role=primary&sort=recent",
        [ok(&page)],
    ))
    .await;
    rig.sign_in().await;
    let key = ListKey::ArtistTracks {
        id: "11".into(),
        role: ArtistRole::Primary,
        sort: TracksSort::Recent,
    };
    let id = rig.library.open(key);
    loaded(&rig, id.trim_start_matches("list:"), 5).await;

    assert!(
        rig.library
            .play_artist_years("11", ArtistRole::Primary, Some("soundcloud:tracks:5"))
            .await
    );
    let queue = rig.player.queue();
    assert_eq!(
        queue.tracks,
        vec![
            "soundcloud:tracks:2",
            "soundcloud:tracks:5",
            "soundcloud:tracks:1",
            "soundcloud:tracks:4",
        ]
    );
    assert_eq!(
        rig.player.now().track.as_deref(),
        Some("soundcloud:tracks:5")
    );
}

#[tokio::test]
async fn artist_snippets_paginates_by_page_size_and_respects_sort() {
    let page0_items: Vec<_> = (1..=30)
        .map(|id| dated_track(id, Some(2024), Some("2024-06-15"), false))
        .collect();
    let page0 = json!({
        "collection": page0_items,
        "page": 0,
        "page_size": 30,
    })
    .to_string();
    let page1 = json!({
        "collection": [
            dated_track(31, Some(2023), Some("2023-03-01"), false),
            dated_track(32, Some(2022), Some("2022-01-10"), false),
        ],
        "page": 1,
        "page_size": 30,
    })
    .to_string();
    let recent_page = json!({
        "collection": [
            dated_track(40, Some(2025), Some("2025-01-05"), false),
        ],
        "page": 0,
        "page_size": 30,
    })
    .to_string();
    let rig = rig(Script::default()
        .on(
            "/artists/11/snippets?limit=30&page=0&sort=popular",
            [ok(&page0)],
        )
        .on(
            "/artists/11/snippets?limit=30&page=1&sort=popular",
            [ok(&page1)],
        )
        .on(
            "/artists/11/snippets?limit=30&page=0&sort=recent",
            [ok(&recent_page)],
        ))
    .await;
    rig.sign_in().await;

    let popular = ListKey::ArtistSnippets {
        id: "11".into(),
        sort: TracksSort::Popular,
    };
    let popular_id = rig.library.open(popular.clone());
    loaded(&rig, popular_id.trim_start_matches("list:"), 30).await;
    let view0 = rig.app.store().get(&popular_id).unwrap();
    assert_eq!(view0.value["more"], true);

    let track1 = rig.app.store().get("track:soundcloud:tracks:1").unwrap();
    assert_eq!(track1.value["enrichment"]["release_year"], 2024);
    assert_eq!(track1.value["enrichment"]["release_date"], "2024-06-15");

    rig.library.more(&popular);
    loaded(&rig, popular_id.trim_start_matches("list:"), 32).await;
    let view1 = rig.app.store().get(&popular_id).unwrap();
    assert_eq!(view1.value["more"], false);

    let recent = ListKey::ArtistSnippets {
        id: "11".into(),
        sort: TracksSort::Recent,
    };
    let recent_id = rig.library.open(recent);
    loaded(&rig, recent_id.trim_start_matches("list:"), 1).await;
    let recent_view = rig.app.store().get(&recent_id).unwrap();
    assert_eq!(recent_view.value["more"], false);
}

#[tokio::test]
async fn artist_snippets_plays_and_skips_wanted() {
    let page = json!({
        "collection": [
            dated_track(1, Some(2024), Some("2024-01-01"), false),
            dated_track(2, Some(2024), Some("2024-02-01"), false),
            dated_track(3, Some(2024), Some("2024-03-01"), true),
        ],
        "page": 0,
        "page_size": 30,
    })
    .to_string();
    let rig = rig(Script::default().on(
        "/artists/11/snippets?limit=30&page=0&sort=popular",
        [ok(&page)],
    ))
    .await;
    rig.sign_in().await;

    let key = ListKey::ArtistSnippets {
        id: "11".into(),
        sort: TracksSort::Popular,
    };
    assert!(
        rig.library
            .play(&key, Some("soundcloud:tracks:2"), false)
            .await
    );
    let queue = rig.player.queue();
    assert_eq!(
        queue.tracks,
        vec!["soundcloud:tracks:1", "soundcloud:tracks:2"]
    );
    assert_eq!(
        rig.player.now().track.as_deref(),
        Some("soundcloud:tracks:2")
    );
}
