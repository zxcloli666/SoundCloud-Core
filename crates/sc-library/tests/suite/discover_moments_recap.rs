use crate::common;

use common::{Script, encoded, get, hit_body, loaded, ok, open, rig, settle, track_json, urn};
use sc_library::{Library, ListKey, SearchMode, build_recap};
use serde_json::{Value, json};

fn track_with_genre(id: i64, genre: &str, flagged: bool) -> Value {
    let mut track = track_json(id);
    if let Some(obj) = track.as_object_mut() {
        obj.insert("genre".into(), json!(genre));
        if flagged {
            obj.insert("access".into(), json!("preview"));
            obj.insert("policy".into(), json!("SNIP"));
        }
    }
    track
}

fn wanted_track(id: i64) -> Value {
    let mut track = track_json(id);
    if let Some(obj) = track.as_object_mut() {
        obj.insert("enrichment".into(), json!({ "availability": "wanted" }));
    }
    track
}

fn related_path(id: i64) -> String {
    format!("/tracks/{}/related", encoded(&urn(id)))
}

#[tokio::test]
async fn genre_shelves_compute_shares_and_play_only_the_clicked_shelf() {
    let liked = json!({
        "collection": [
            track_with_genre(1, "House", false),
            track_with_genre(2, "House", false),
            track_with_genre(3, "Phonk", false),
        ]
    });
    let rel_house: Vec<Value> = (10..=15)
        .map(|id| track_with_genre(id, "House", id == 12))
        .collect();
    let rel_phonk: Vec<Value> = (20..=24)
        .map(|id| track_with_genre(id, "Phonk", false))
        .collect();
    let mut combined = rel_house.clone();
    combined.extend(rel_phonk.clone());
    let rel_body = json!({ "collection": combined }).to_string();
    let script = Script::default()
        .on("/me/likes/tracks", [ok(&liked.to_string())])
        .on(&related_path(1), [ok(&rel_body)])
        .on(&related_path(2), [ok(&rel_body)])
        .on(&related_path(3), [ok(&rel_body)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "discover_feed" })).await;
    loaded(&rig, "discover_feed", 11).await;

    let view = get(&rig.app, "list:discover_feed").unwrap();
    let genres = view["page"]["genres"].as_array().unwrap();
    assert_eq!(genres.len(), 2);
    assert_eq!(genres[0]["genre"], "house");
    assert_eq!(genres[0]["color"], "#ff7a59");
    assert!((genres[0]["share"].as_f64().unwrap() - 2.0 / 3.0).abs() < 1e-6);
    assert_eq!(genres[1]["genre"], "phonk");
    assert_eq!(genres[1]["color"], "#c026d3");

    let expected: Vec<String> = genres[0]["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();

    let started = rig
        .call(
            "library.play_genre_shelf",
            json!({ "genre": "house", "start": expected[1] }),
        )
        .await;
    assert_eq!(started, true);
    let queue = get(&rig.app, "player.queue").unwrap();
    let queued: Vec<String> = queue["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(queued, expected);
    assert!(queued.contains(&urn(12)));
    assert!(!queued.contains(&urn(20)));
    let now = get(&rig.app, "player.now").unwrap();
    assert_eq!(now["track"], expected[1]);

    let from_head = rig
        .call("library.play_genre_shelf", json!({ "genre": "house" }))
        .await;
    assert_eq!(from_head, true);
    let now_head = get(&rig.app, "player.now").unwrap();
    assert_eq!(now_head["track"], expected[0]);
}

#[tokio::test]
async fn play_album_skips_wanted_tracks_and_ignores_soundcloud_flags() {
    let album_ok = json!({
        "id": "al1",
        "title": "Afterlight",
        "type": "ep",
        "release_year": 2026,
        "primary_artist": { "id": "a1", "name": "Mira", "role": "primary" },
        "artists": [{ "id": "a1", "name": "Mira", "role": "primary" }],
        "tracks": [
            track_with_genre(61, "Ambient", false),
            track_with_genre(62, "Ambient", true),
            wanted_track(63),
            track_with_genre(64, "Ambient", false),
        ],
    });
    let album_flagged = json!({
        "id": "al-flagged",
        "title": "Flagged",
        "type": "single",
        "release_year": 2026,
        "primary_artist": { "id": "a1", "name": "Mira", "role": "primary" },
        "artists": [{ "id": "a1", "name": "Mira", "role": "primary" }],
        "tracks": [
            track_with_genre(65, "Ambient", true),
            wanted_track(66),
        ],
    });
    let script = Script::default()
        .on("/albums/al1", [ok(&album_ok.to_string())])
        .on("/albums/al-flagged", [ok(&album_flagged.to_string())]);
    let rig = rig(script).await;
    rig.sign_in().await;

    assert_eq!(
        rig.call("library.play_album", json!({ "id": "al-flagged" }))
            .await,
        true
    );
    assert_eq!(get(&rig.app, "player.now").unwrap()["track"], urn(65));

    assert_eq!(
        rig.call("library.play_album", json!({ "id": "al1" })).await,
        true
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(61), urn(62), urn(64)]));
    assert_eq!(queue["context"], json!({ "kind": "album", "id": "al1" }));
    assert_eq!(get(&rig.app, "player.now").unwrap()["track"], urn(61));
    assert_eq!(get(&rig.app, "player.now").unwrap()["playing"], true);

    assert_eq!(
        rig.call("library.play_album", json!({ "id": "al1" })).await,
        true
    );
    assert_eq!(get(&rig.app, "player.now").unwrap()["track"], urn(61));
    assert_eq!(get(&rig.app, "player.now").unwrap()["playing"], false);

    assert_eq!(
        rig.call("library.play_album", json!({ "id": "al1" })).await,
        true
    );
    assert_eq!(get(&rig.app, "player.now").unwrap()["track"], urn(61));
    assert_eq!(get(&rig.app, "player.now").unwrap()["playing"], true);
}

#[tokio::test]
async fn play_vibe_territory_plays_only_its_loaded_tracks_in_order() {
    let vibe_body = json!({
        "items": [
            track_with_genre(71, "Techno", false),
            track_with_genre(72, "Techno", true),
            track_with_genre(73, "Techno", false),
        ],
        "status": "ready"
    })
    .to_string();
    let script = Script::default().on("/search/vibe", [ok(&vibe_body)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    let key = ListKey::SearchTracks {
        mode: SearchMode::Vibe,
        q: "techno".into(),
        user: None,
    };
    open(
        &rig,
        json!({ "list": "search_tracks", "mode": "vibe", "q": "techno" }),
    )
    .await;
    loaded(&rig, &key.id(), 3).await;

    let library = rig.app.state::<Library>().clone();
    assert!(library.play_list_slice(&key, Some(&urn(73)), 24));
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(71), urn(72), urn(73)]));
    assert_eq!(get(&rig.app, "player.now").unwrap()["track"], urn(73));
    rig.player.set_shuffle(true);
    assert!(library.play_list_slice(&key, Some(&urn(73)), 24));
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["shuffle"], true);
    assert_eq!(queue["tracks"], json!([urn(71), urn(72), urn(73)]));
    assert_eq!(queue["index"], 2);
}

#[tokio::test]
async fn moments_leave_and_listen_full_steer_wave_and_play_from_moment_start() {
    let wave_body = json!({
        "tracks": [
            { "id": 31, "urn": urn(31), "track": track_with_genre(31, "Ambient", false) },
            { "id": 32, "urn": urn(32), "track": track_with_genre(32, "Ambient", false) },
            { "id": 33, "urn": urn(33), "track": track_with_genre(33, "Ambient", true) },
        ],
        "cursor": "mc1",
    })
    .to_string();
    let script = Script::default()
        .on("/recommendations/wave", [ok(&wave_body)])
        .on(
            "POST /recommendations/wave/feedback",
            [ok(r#"{"cursor":"mc2"}"#)],
        )
        .on("POST /events", [ok("{}")]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "moments" })).await;
    loaded(&rig, "moments:", 3).await;

    rig.call(
        "library.moment_leave",
        json!({ "urn": urn(31), "share": 0.25, "finished": false }),
    )
    .await;
    let server = &rig.server;
    settle("skip event", || server.count("/events") > 0).await;
    let events = hit_body(&rig, "POST", "/events");
    assert_eq!(events[0]["eventType"], "skip");
    assert_eq!(events[0]["scTrackId"], urn(31));

    let flagged = rig
        .call(
            "library.moment_listen_full",
            json!({ "urn": urn(33), "start_ms": 15_000 }),
        )
        .await;
    assert_eq!(flagged, true);

    let ok_full = rig
        .call(
            "library.moment_listen_full",
            json!({ "urn": urn(32), "start_ms": 42_000 }),
        )
        .await;
    assert_eq!(ok_full, true);
    let now = get(&rig.app, "player.now").unwrap();
    assert_eq!(now["track"], urn(32));
}

#[tokio::test]
async fn stats_year_builds_recap_summary_in_core() {
    let body = json!({
        "period": "year",
        "unit": "month",
        "from": "2026-01",
        "to": "2026-12",
        "totals": { "plays": 240, "listenedMs": 180_000_000, "tracks": 95, "artists": 31 },
        "topTracks": [
            { "trackUrn": urn(1), "title": "One", "artistName": "A", "plays": 40, "listenedMs": 10_000_000 },
            { "trackUrn": urn(2), "title": "Two", "artistName": "B", "plays": 30, "listenedMs": 8_000_000 },
            { "trackUrn": urn(3), "title": "Three", "artistName": "C", "plays": 20, "listenedMs": 6_000_000 },
        ],
        "topArtists": [
            { "artistName": "A", "plays": 80, "tracks": 6, "listenedMs": 20_000_000 }
        ],
        "timeline": [{ "date": "2026-06", "plays": 40, "listenedMs": 10_000_000 }],
        "rhythm": [{ "weekday": 6, "hour": 23, "plays": 55 }]
    })
    .to_string();
    let script = Script::default().on("/history/stats", [ok(&body)]);
    let rig = rig(script).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "stats", "period": "year", "offset": 0 }),
    )
    .await;
    settle("stats loaded", || {
        get(&rig.app, "list:stats:year:0")
            .and_then(|v| v["page"]["stats"].as_object().cloned())
            .is_some()
    })
    .await;
    let view = get(&rig.app, "list:stats:year:0").unwrap();
    let stats: sc_library::Stats = serde_json::from_value(view["page"]["stats"].clone()).unwrap();
    let recap = build_recap(&stats, 2026);
    assert!(recap.ready);
    assert_eq!(recap.minutes, 3000);
    assert_eq!(recap.days, 2);
    assert_eq!(recap.top_tracks.len(), 3);
    assert_eq!(recap.top_artist.as_ref().unwrap().artist_name, "A");
}
