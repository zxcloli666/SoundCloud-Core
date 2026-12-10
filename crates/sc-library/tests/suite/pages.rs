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
            "/artists/a1/tracks?role=featured&sort=recent&limit=200",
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
