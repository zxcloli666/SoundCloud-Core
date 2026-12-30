use crate::common;

use common::{
    ME, Rig, Script, encoded, failing, get, hit_body, loaded, ok, open, page, paged, playlist_urn,
    rig, settle, status, track_json, urn,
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
            "/artists/a1/tracks?limit=200&page=0&role=featured&sort=recent",
            [paged(
                vec![track_json(3), track_json(4)],
                false,
                Value::Null,
            )],
        )
        .on("/artists/a1/covers?limit=80&page=0", [page([5], false)])
        .on("/artists/a1/albums", [ok(&albums.to_string())])
        .on("/artists/a1/star", [ok(&star.to_string())]))
    .await;
    rig.sign_in().await;
    open(&rig, json!({ "list": "artist", "id": "a1" })).await;
    loaded(&rig, "artist:a1", 2).await;
    let page = view(&rig, "artist:a1")["page"].clone();
    assert_eq!(page["page"], "artist");
    assert_eq!(page["artist"]["avatar_url"], "https://img/mira.jpg");
    assert_eq!(page["artist"]["track_count_primary"], 12);
    assert_eq!(
        page["artist"]["sc_accounts"],
        json!([{ "sc_user_id": "5", "role": "main", "source": "mb", "verified": true }])
    );
    assert_eq!(
        page["artist"]["related_artists"][0]["avatar_url"],
        Value::Null
    );
    assert!(page["artist"].get("scAccounts").is_none());
    assert!(page["artist"].get("popular_tracks").is_none());
    assert_eq!(rig.items("artist:a1"), [urn(1), urn(2)]);
    assert_eq!(rig.track(&urn(1))["title"], "track 1");
    open(
        &rig,
        json!({ "list": "artist_tracks", "id": "a1", "role": "featured", "sort": "recent" }),
    )
    .await;
    loaded(&rig, "artist_tracks:a1:featured:recent", 2).await;
    assert_eq!(
        view(&rig, "artist_tracks:a1:featured:recent")["more"],
        false
    );
    open(&rig, json!({ "list": "artist_covers", "id": "a1" })).await;
    loaded(&rig, "artist_covers:a1", 1).await;
    open(&rig, json!({ "list": "artist_albums", "id": "a1" })).await;
    let albums = page_of(&rig, "artist_albums:a1").await;
    assert_eq!(
        albums,
        json!({ "page": "artist_albums", "albums": [
            {
                "id": "al1",
                "album_id": null,
                "sc_playlist_urn": null,
                "title": "First",
                "kind": "album",
                "release_year": 2020,
                "release_date": null,
                "cover_url": "https://img/al1.jpg",
                "role": "primary",
                "available_track_count": null,
                "total_track_count": null,
            },
            {
                "id": "al2",
                "album_id": null,
                "sc_playlist_urn": null,
                "title": "Guest",
                "kind": "single",
                "release_year": null,
                "release_date": null,
                "cover_url": null,
                "role": "featured",
                "available_track_count": null,
                "total_track_count": null,
            },
        ] })
    );
    open(&rig, json!({ "list": "artist_star", "id": "a1" })).await;
    assert_eq!(
        page_of(&rig, "artist_star:a1").await,
        json!({ "page": "star", "star": { "premium": true, "aura_id": "sunset", "custom_hex": null, "source_sc_user_id": "5" } })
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
    assert_eq!(page["album"]["sc_playlist_urn"], playlist_urn(3));
    assert_eq!(page["album"]["primary_artist"]["name"], "Mira");
    assert_eq!(
        page["album"]["artists"][0]["avatar_url"],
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
    open(&rig, json!({ "list": "user_aura", "urn": ME })).await;
    assert_eq!(
        page_of(&rig, &list).await,
        json!({ "page": "aura", "aura": { "aura_id": "sunset", "custom_hex": null } })
    );
    let app = rig.app.clone();
    let failing_pick = tokio::spawn(async move {
        app.dispatch(
            "library.aura_set",
            json!({ "aura_id": "ocean", "custom_hex": "#000000" }),
        )
        .await
    });
    settle("shown at once", || {
        view(&rig, &list)["page"]["aura"]["aura_id"] == "ocean"
    })
    .await;
    assert_eq!(view(&rig, &list)["page"]["aura"]["custom_hex"], Value::Null);
    refusal.open();
    assert_eq!(failing_pick.await.unwrap().unwrap_err().code, "failed");
    assert_eq!(view(&rig, &list)["page"]["aura"]["aura_id"], "sunset");
    let (first, last) = tokio::join!(
        rig.app
            .dispatch("library.aura_set", json!({ "aura_id": "ocean" })),
        rig.app.dispatch(
            "library.aura_set",
            json!({ "aura_id": "custom", "custom_hex": "#112233" })
        ),
    );
    assert_eq!(first.unwrap(), json!(false));
    assert_eq!(last.unwrap(), json!(true));
    assert_eq!(
        view(&rig, &list)["page"]["aura"],
        json!({ "aura_id": "custom", "custom_hex": "#112233" })
    );
    assert_eq!(
        hit_body(&rig, "PUT", "/me/aura"),
        [
            json!({ "aura_id": "ocean", "custom_hex": null }),
            json!({ "aura_id": "custom", "custom_hex": "#112233" }),
        ]
    );
    assert_eq!(
        failing(&rig, "library.aura_set", json!({ "auraId": "x" })).await,
        "bad_args"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn discover_charts_page_preserves_snake_case_fields_for_roundtrip() {
    let charts = json!({
        "window": "7d",
        "computed_at": "2026-12-21T00:00:00Z",
        "items": [
            {
                "rank": 1,
                "prev_rank": 3,
                "unique_listeners": 142,
                "capped_plays": 510,
                "track": track_json(1)
            }
        ]
    });
    let rig = rig(Script::default().on("/discover/charts", [ok(&charts.to_string())])).await;
    rig.sign_in().await;
    open(
        &rig,
        json!({ "list": "discover_charts", "window": "7d", "limit": 50 }),
    )
    .await;
    let page = page_of(&rig, "discover_charts:7d:50").await;
    assert_eq!(page["page"], "charts");
    let decoded: sc_library::DiscoverChartResponse =
        serde_json::from_value(page["charts"].clone()).unwrap();
    assert_eq!(decoded.computed_at.as_deref(), Some("2026-12-21T00:00:00Z"));
    assert_eq!(decoded.items.len(), 1);
    assert_eq!(decoded.items[0].prev_rank, Some(3));
    assert_eq!(decoded.items[0].unique_listeners, 142);
    assert_eq!(decoded.items[0].capped_plays, 510);
}
