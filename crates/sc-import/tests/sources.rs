mod common;

use std::fs;
use std::sync::{Arc, Mutex};

use sc_api::testing::{Reply, Server};
use sc_import::{CHUNK_FAMILY, Endpoints, STATE_KEY};
use serde_json::{Value, json};

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, track_json, wait_slice};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn detects_sources_previews_text_and_picks_list_files() {
    let api = Server::start(|hit| match hit.path.split('?').next().unwrap_or("") {
        "/me" => me_reply(true),
        "/me/subscription" => subscription_reply(true),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let rig = build_rig(RigSpec::with_api(api.base.clone(), Endpoints::default())).await;

    let cases = [
        (
            "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M",
            json!("spotify"),
        ),
        ("spotify:track:4cOdK2wGLETKBW3PvgPWqT", json!("spotify")),
        (
            "https://music.yandex.ru/users/u1/playlists/3",
            json!("yandex"),
        ),
        (
            "https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI",
            json!("youtube"),
        ),
        ("https://youtu.be/dQw4w9WgXcQ", json!("youtube")),
        ("Artist - Track", Value::Null),
    ];
    for (input, expected) in cases {
        let out = rig
            .app
            .dispatch("import.detect", json!({ "input": input }))
            .await
            .unwrap();
        assert_eq!(out, expected, "detect({input})");
    }

    let plain = rig
        .app
        .dispatch(
            "import.text_preview",
            json!({ "text": "Boris Brejcha - Gravity\nMoby - Porcelain\n" }),
        )
        .await
        .unwrap();
    assert_eq!(plain, json!({ "count": 2, "vk": false }));

    let vk = rig
        .app
        .dispatch(
            "import.text_preview",
            json!({ "text": "Gravity\nBoris Brejcha\n6:10\nNumb\nLinkin Park\n3:07\n" }),
        )
        .await
        .unwrap();
    assert_eq!(vk, json!({ "count": 2, "vk": true }));

    let list_file = rig.dir.path().join("tracks.tsv");
    fs::write(&list_file, "Daft Punk\tOne More Time\nMoby\tPorcelain\n").unwrap();
    rig.picker.answer([list_file]);
    let picked = rig
        .app
        .dispatch("import.pick_list_file", Value::Null)
        .await
        .unwrap();
    assert_eq!(picked["preview"]["count"], 2);
    assert_eq!(picked["preview"]["vk"], false);
    assert!(picked["text"].as_str().unwrap().contains("One More Time"));
    assert!(picked.get("path").is_none());

    let bad_file = rig.dir.path().join("notes.exe");
    fs::write(&bad_file, "nope").unwrap();
    rig.picker.answer([bad_file]);
    let err = rig
        .app
        .dispatch("import.pick_list_file", Value::Null)
        .await
        .unwrap_err();
    assert_eq!(err.code, "bad_file");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reads_ym_library_spotify_youtube_and_ym_likes_with_order() {
    let saved_orders: Arc<Mutex<Vec<Vec<String>>>> = Arc::new(Mutex::default());
    let orders_ref = saved_orders.clone();
    let api = Server::start(move |hit| {
        let path = hit.path.split('?').next().unwrap_or("");
        match (hit.method.as_str(), path) {
            ("GET", "/me") => me_reply(true),
            ("GET", "/me/subscription") => subscription_reply(true),
            ("POST", "/tracks/match") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let results: Vec<Value> = body["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|item| {
                        let title = item["title"].as_str().unwrap_or("");
                        let id = match title {
                            "OldSong" => Some("soundcloud:tracks:10"),
                            "NewSong" => Some("soundcloud:tracks:20"),
                            "Gravity" => Some("soundcloud:tracks:30"),
                            "Bangarang" => Some("soundcloud:tracks:40"),
                            _ => None,
                        };
                        json!({ "urn": id })
                    })
                    .collect();
                Reply::json(200, &json!({ "results": results }).to_string())
            }
            ("GET", "/tracks") => Reply::json(
                200,
                &json!({
                    "collection": [
                        track_json(10, "OldSong", "ArtistA"),
                        track_json(20, "NewSong", "ArtistB"),
                        track_json(30, "Gravity", "Boris Brejcha"),
                        track_json(40, "Bangarang", "Skrillex"),
                    ]
                })
                .to_string(),
            ),
            ("GET", "/me/playlists") => Reply::json(200, r#"{"collection":[],"has_more":false}"#),
            ("GET", "/me/sync") => Reply::json(200, r#"{"playlistCreates":[]}"#),
            ("POST", "/playlists") => {
                let body: Value = serde_json::from_str(&hit.body).unwrap();
                let urns: Vec<String> = body["playlist"]["tracks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| t["urn"].as_str().unwrap().to_string())
                    .collect();
                orders_ref.lock().unwrap().push(urns);
                Reply::json(
                    200,
                    r#"{"urn":"soundcloud:playlists:1","title":"Yandex Music","track_count":2,"artwork_url":null,"permalink_url":"https://sc/p1","user":{"username":"Tester"}}"#,
                )
            }
            _ => Reply::json(200, "{}"),
        }
    })
    .await;

    let ym = Server::start(|hit| {
        if hit.header("authorization") != Some("OAuth ym-secret-1") {
            return Reply::json(401, "{}");
        }
        match hit.path.as_str() {
            "/account/status" => Reply::json(200, r#"{"result":{"account":{"uid":42}}}"#),
            "/users/42/playlists/list" => Reply::json(
                200,
                r#"{"result":[{"kind":3,"title":"Road","trackCount":12}]}"#,
            ),
            "/users/42/likes/tracks" => Reply::json(
                200,
                r#"{"result":{"library":{"tracks":[
                    {"id":"1","timestamp":"2020-01-01T00:00:00+00:00"},
                    {"id":"2","timestamp":"2024-06-01T00:00:00+00:00"}
                ]}}}"#,
            ),
            "/tracks?trackIds=2,1" => Reply::json(
                200,
                r#"{"result":[
                    {"id":"1","title":"OldSong","durationMs":180000,"artists":[{"name":"ArtistA"}]},
                    {"id":"2","title":"NewSong","durationMs":200000,"artists":[{"name":"ArtistB"}]}
                ]}"#,
            ),
            _ => Reply::json(404, "{}"),
        }
    })
    .await;

    let spotify = Server::start(|hit| {
        if hit.path == "/embed/playlist/37i9dQZF1DXcBWIGoYBM5M" {
            return Reply::html(
                200,
                r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Spot Mix","trackList":[{"title":"Gravity","subtitle":"Boris Brejcha","duration":215000}]}}}}}}</script></html>"#,
            );
        }
        Reply::json(404, "{}")
    })
    .await;

    let youtube = Server::start(|hit| {
        if hit.path.starts_with("/youtubei/v1/browse") {
            return Reply::json(
                200,
                r#"{"metadata":{"playlistMetadataRenderer":{"title":"YT Mix"}},"contents":{"playlistVideoRenderer":{"videoId":"abc12345678","title":{"simpleText":"Skrillex - Bangarang (Official Video)"},"shortBylineText":{"simpleText":"Skrillex VEVO"},"lengthSeconds":"215"}}}"#,
            );
        }
        Reply::json(404, "{}")
    })
    .await;

    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            spotify: spotify.base.clone(),
            yandex: ym.base.clone(),
            youtube: youtube.base.clone(),
        },
    ))
    .await;

    let lib = rig
        .app
        .dispatch(
            "import.ym_library",
            json!({ "token": "https://music.yandex.ru/#access_token=ym-secret-1&expires=999" }),
        )
        .await
        .unwrap();
    assert_eq!(lib["owner"], "42");
    assert_eq!(lib["playlists"][0]["title"], "Road");

    rig.app
        .dispatch("settings.patch", json!({ "ymImportOrder": "oldest" }))
        .await
        .unwrap();
    rig.app
        .dispatch("import.start", json!({ "kind": "ym_likes" }))
        .await
        .unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    rig.app.dispatch("import.save", Value::Null).await.unwrap();
    wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "done").await;
    assert_eq!(
        saved_orders.lock().unwrap()[0],
        vec!["soundcloud:tracks:10", "soundcloud:tracks:20"]
    );

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "link",
                "url": "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"
            }),
        )
        .await
        .unwrap();
    let review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(review["title"], "Spot Mix");
    assert_eq!(
        slice(&rig.app, &format!("{CHUNK_FAMILY}0"))["rows"][0]["urn"],
        "soundcloud:tracks:30"
    );

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "link",
                "url": "https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"
            }),
        )
        .await
        .unwrap();
    let yt_review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(yt_review["title"], "YT Mix");
    assert_eq!(
        slice(&rig.app, &format!("{CHUNK_FAMILY}0"))["rows"][0]["urn"],
        "soundcloud:tracks:40"
    );
}
