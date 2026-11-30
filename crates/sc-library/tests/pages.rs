mod common;

use common::{
    ME, Rig, Script, current, encoded, failing, get, hit_body, loaded, ok, open, page, paged,
    playlist_urn, rig, settle, status, track_json, urn,
};
use sc_api::testing::Gate;
use serde_json::{Value, json};

fn view(rig: &Rig, list: &str) -> Value {
    get(&rig.app, &format!("list:{list}")).unwrap_or(Value::Null)
}

async fn page_of(rig: &Rig, list: &str) -> Value {
    let app = rig.app.clone();
    let key = format!("list:{list}");
    settle(&key.clone(), move || {
        get(&app, &key).is_some_and(|view| !view["page"].is_null())
    })
    .await;
    view(rig, list)["page"].clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_artist_page_splits_into_its_tracks_and_its_document() {
    let artist = json!({
        "id": "a1",
        "name": "Mira",
        "avatar_url": "https://img/mira.jpg",
        "confidence": 0.9,
        "socials": [{ "kind": "instagram", "url": "https://instagram.com/mira", "source": "mb", "verified": true }],
        "sc_accounts": [{ "sc_user_id": "5", "role": "main", "source": "mb", "verified": true }],
        "track_count_primary": 12,
        "related_artists": [{ "id": "a2", "name": "Nox", "avatar_url": null, "weight": 0.4 }],
        "popular_tracks": [track_json(1), track_json(2)],
    });
    let albums = json!([
        { "id": "al1", "title": "First", "type": "album", "release_year": 2020, "cover_url": "https://img/al1.jpg", "role": "primary" },
        { "id": "al2", "title": "Guest", "type": "single", "role": "featured" },
    ]);
    let star = json!({ "premium": true, "aura_id": "sunset", "custom_hex": null, "source_sc_user_id": "5" });
    let rig = rig(Script::default()
        .on("/artists/a1", [ok(&artist.to_string())])
        .on(
            "/artists/a1/tracks?role=featured&sort=recent&limit=80",
            [paged(
                vec![track_json(3), track_json(4)],
                false,
                Value::Null,
            )],
        )
        .on("/artists/a1/covers?limit=80", [page([5], false)])
        .on("/artists/a1/albums", [ok(&albums.to_string())])
        .on("/artists/a1/star", [ok(&star.to_string())]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "artist", "id": "a1" })).await;
    loaded(&rig, "artist:a1", 2).await;
    let page = view(&rig, "artist:a1")["page"].clone();
    assert_eq!(page["page"], "artist");
    assert_eq!(page["artist"]["avatarUrl"], "https://img/mira.jpg");
    assert_eq!(page["artist"]["trackCountPrimary"], 12);
    assert_eq!(
        page["artist"]["scAccounts"],
        json!([{ "scUserId": "5", "role": "main", "source": "mb", "verified": true }])
    );
    assert_eq!(
        page["artist"]["relatedArtists"][0]["avatarUrl"],
        Value::Null
    );
    assert!(page["artist"].get("sc_accounts").is_none());
    assert!(page["artist"].get("popular_tracks").is_none());
    assert_eq!(rig.items("artist:a1"), [urn(1), urn(2)]);
    assert_eq!(rig.track(&urn(1))["title"], "track 1");
    open(
        &rig,
        json!({ "list": "artistTracks", "id": "a1", "role": "featured", "sort": "recent" }),
    )
    .await;
    loaded(&rig, "artist_tracks:a1:featured:recent", 2).await;
    assert_eq!(
        view(&rig, "artist_tracks:a1:featured:recent")["more"],
        false
    );
    open(&rig, json!({ "list": "artistCovers", "id": "a1" })).await;
    loaded(&rig, "artist_covers:a1", 1).await;
    open(&rig, json!({ "list": "artistAlbums", "id": "a1" })).await;
    let albums = page_of(&rig, "artist_albums:a1").await;
    assert_eq!(
        albums,
        json!({ "page": "artistAlbums", "albums": [
            { "id": "al1", "title": "First", "kind": "album", "releaseYear": 2020, "coverUrl": "https://img/al1.jpg", "role": "primary" },
            { "id": "al2", "title": "Guest", "kind": "single", "releaseYear": null, "coverUrl": null, "role": "featured" },
        ] })
    );
    open(&rig, json!({ "list": "artistStar", "id": "a1" })).await;
    assert_eq!(
        page_of(&rig, "artist_star:a1").await,
        json!({ "page": "star", "star": { "premium": true, "auraId": "sunset", "customHex": null, "sourceScUserId": "5" } })
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_album_page_keeps_its_tracks_as_entities() {
    let album = json!({
        "id": "al1",
        "title": "First",
        "type": "ep",
        "release_year": 2021,
        "sc_playlist_urn": playlist_urn(3),
        "primary_artist": { "id": "a1", "name": "Mira", "role": "primary" },
        "artists": [{ "id": "a1", "name": "Mira", "role": "primary", "avatar_url": "https://img/mira.jpg" }],
        "tracks": [track_json(4), track_json(5)],
    });
    let rig = rig(Script::default().on("/albums/al1", [ok(&album.to_string())])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "album", "id": "al1" })).await;
    loaded(&rig, "album:al1", 2).await;
    let page = view(&rig, "album:al1")["page"].clone();
    assert_eq!(page["page"], "album");
    assert_eq!(page["album"]["kind"], "ep");
    assert_eq!(page["album"]["scPlaylistUrn"], playlist_urn(3));
    assert_eq!(page["album"]["primaryArtist"]["name"], "Mira");
    assert_eq!(
        page["album"]["artists"][0]["avatarUrl"],
        "https://img/mira.jpg"
    );
    assert!(page["album"].get("tracks").is_none());
    assert_eq!(rig.items("album:al1"), [urn(4), urn(5)]);
    assert_eq!(rig.track(&urn(5))["title"], "track 5");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_aura_shows_at_once_keeps_the_last_pick_and_comes_back_on_error() {
    let path = format!("/users/{}/aura", encoded(ME));
    let refusal = Gate::closed();
    let rig = rig(Script::default()
        .on(&path, [ok(r#"{"aura_id":"sunset","custom_hex":null}"#)])
        .on(
            "PUT /me/aura",
            [
                status(422, "bad_aura").until(&refusal),
                ok(r##"{"aura_id":"custom","custom_hex":"#112233"}"##),
            ],
        ))
    .await;
    rig.sign_in().await;
    let list = format!("user_aura:{ME}");
    open(&rig, json!({ "list": "userAura", "urn": ME })).await;
    assert_eq!(
        page_of(&rig, &list).await,
        json!({ "page": "aura", "aura": { "auraId": "sunset", "customHex": null } })
    );
    let app = rig.app.clone();
    let failing_pick = tokio::spawn(async move {
        app.dispatch(
            "library.aura_set",
            json!({ "auraId": "ocean", "customHex": "#000000" }),
        )
        .await
    });
    settle("shown at once", || {
        view(&rig, &list)["page"]["aura"]["auraId"] == "ocean"
    })
    .await;
    assert_eq!(view(&rig, &list)["page"]["aura"]["customHex"], Value::Null);
    refusal.open();
    assert_eq!(failing_pick.await.unwrap().unwrap_err().code, "failed");
    assert_eq!(view(&rig, &list)["page"]["aura"]["auraId"], "sunset");
    let (first, last) = tokio::join!(
        rig.app
            .dispatch("library.aura_set", json!({ "auraId": "ocean" })),
        rig.app.dispatch(
            "library.aura_set",
            json!({ "auraId": "custom", "customHex": "#112233" })
        ),
    );
    assert_eq!(first.unwrap(), json!(false));
    assert_eq!(last.unwrap(), json!(true));
    assert_eq!(
        view(&rig, &list)["page"]["aura"],
        json!({ "auraId": "custom", "customHex": "#112233" })
    );
    assert_eq!(
        hit_body(&rig, "PUT", "/me/aura"),
        [
            json!({ "aura_id": "ocean", "custom_hex": null }),
            json!({ "aura_id": "custom", "custom_hex": "#112233" }),
        ]
    );
    assert_eq!(
        failing(&rig, "library.aura_set", json!({ "aura_id": "x" })).await,
        "bad_args"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn listening_stats_fill_the_charts_play_the_top_and_follow_a_history_clear() {
    let stats = json!({
        "period": "week",
        "unit": "day",
        "from": "2026-11-23",
        "to": "2026-11-29",
        "totals": { "plays": 30, "listenedMs": 600000, "tracks": 5, "artists": 3 },
        "previous": { "plays": 20, "listenedMs": 600000, "tracks": 10, "artists": 0 },
        "topTracks": [
            { "trackUrn": urn(1), "title": "track 1", "artistName": "artist 1", "duration": 180000, "plays": 10, "listenedMs": 1000 },
            { "trackUrn": urn(9), "title": "gone", "artistName": "x", "artistUrn": "soundcloud:users:9", "duration": 1000, "plays": 3, "listenedMs": 500 },
        ],
        "topArtists": [{ "artistName": "artist 1", "plays": 10, "tracks": 1, "listenedMs": 1000 }],
        "timeline": [{ "date": "2026-11-24", "plays": 5, "listenedMs": 1000 }],
        "rhythm": [
            { "weekday": 1, "hour": 2, "plays": 5 },
            { "weekday": 3, "hour": 9, "plays": 2 },
            { "weekday": 9, "hour": 2, "plays": 100 },
        ],
    });
    let stats_path = "/history/stats?period=week&utcOffset=180";
    let rig = rig(Script::default()
        .on(stats_path, [ok(&stats.to_string())])
        .on("DELETE /history", [ok("{}")]))
    .await;
    rig.sign_in().await;
    let key = json!({ "list": "stats", "period": "week", "offset": 180 });
    open(&rig, key.clone()).await;
    let page = page_of(&rig, "stats:week:180").await;
    let stats = &page["stats"];
    assert_eq!(page["page"], "stats");
    assert_eq!(stats["bars"].as_array().unwrap().len(), 7);
    assert_eq!(
        stats["bars"][1],
        json!({ "key": "2026-11-24", "plays": 5, "listenedMs": 1000 })
    );
    assert_eq!(
        stats["delta"],
        json!({ "plays": 50, "listenedMs": 0, "tracks": -50, "artists": null })
    );
    assert_eq!(stats["rhythm"]["total"], 7);
    assert_eq!(stats["rhythm"]["max"], 5);
    assert_eq!(stats["rhythm"]["peakHour"], 2);
    assert_eq!(stats["rhythm"]["peakWeekday"], 0);
    assert_eq!(stats["rhythm"]["kind"], "night");
    assert_eq!(stats["topTracks"][1]["trackUrn"], urn(9));
    let played = rig
        .call("library.play", json!({ "key": key, "start": urn(9) }))
        .await;
    assert_eq!(played, json!(true));
    assert_eq!(current(&rig.player), Some(9));
    assert_eq!(rig.player.tracks().len(), 2);
    assert_eq!(rig.player.current().unwrap().user.username, "x");
    assert_eq!(
        rig.call("library.clear_history", json!(null)).await,
        json!(true)
    );
    settle("stats refetched", || rig.hits("/history/stats") == 2).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_history_tab_plays_from_the_picked_entry() {
    let entry = |id: &str, track: i64| {
        json!({
            "id": id,
            "trackUrn": urn(track),
            "title": format!("track {track}"),
            "artistName": format!("artist {track}"),
            "duration": 180000,
            "playedAt": "2026-11-30T09:00:00Z",
        })
    };
    let history = json!({
        "collection": [entry("h1", 1), entry("h2", 2), entry("h3", 1)],
        "total": 3,
    });
    let rig =
        rig(Script::default().on("/history?limit=50&offset=0", [ok(&history.to_string())])).await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "history" })).await;
    loaded(&rig, "history", 3).await;
    let played = rig
        .call(
            "library.play",
            json!({ "key": { "list": "history" }, "start": "h3" }),
        )
        .await;
    assert_eq!(played, json!(true));
    assert_eq!(current(&rig.player), Some(1));
    assert_eq!(rig.player.tracks().len(), 3);
    assert_eq!(view(&rig, "history")["kind"], "history");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_playlist_head_loads_only_the_first_track() {
    let path = format!(
        "/playlists/{}/tracks?limit=1&page=0",
        encoded(&playlist_urn(1))
    );
    let rig = rig(Script::default().on(&path, [page([6], true)])).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "playlistHead", "urn": playlist_urn(1) }),
    )
    .await;
    let list = format!("playlist_head:{}", playlist_urn(1));
    loaded(&rig, &list, 1).await;
    assert_eq!(rig.items(&list), [urn(6)]);
    assert_eq!(view(&rig, &list)["more"], false);
}
