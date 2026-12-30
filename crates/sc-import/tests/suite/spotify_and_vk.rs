use crate::common;

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_api::testing::{Reply, Server};
use sc_import::{Endpoints, HISTORY_KEY, ImportRequest, STATE_KEY, SYNC_KEY};
use serde_json::{Value, json};

use common::{RigSpec, build_rig, me_reply, slice, subscription_reply, track_json, wait_slice};

fn parse_query(path: &str) -> HashMap<String, String> {
    let query = path.split_once('?').map_or("", |(_, q)| q);
    url::form_urlencoded::parse(query.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

fn parse_form(body: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(body.as_bytes())
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect()
}

async fn match_api() -> Server {
    Server::start(|hit| {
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
                    .enumerate()
                    .map(|(idx, _)| json!({ "urn": format!("soundcloud:tracks:{}", idx + 1) }))
                    .collect();
                Reply::json(200, &json!({ "results": results }).to_string())
            }
            ("GET", "/tracks") => Reply::json(
                200,
                &json!({ "collection": [track_json(1, "Track 1", "Artist 1")] }).to_string(),
            ),
            _ => Reply::json(200, "{}"),
        }
    })
    .await
}

#[tokio::test]
async fn spotify_token_library_likes_playlist_album_and_security() {
    let secret = "BQD_SUPER_SECRET_SPOTIFY_TOKEN_999";
    let api = match_api().await;
    let spotify_api = Server::start(move |hit| {
        if hit.header("authorization") != Some(&format!("Bearer {secret}")) {
            return Reply::json(401, r#"{"error":{"status":401}}"#);
        }
        let path = hit.path.split('?').next().unwrap_or("");
        let query = parse_query(&hit.path);
        let offset: usize = query.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
        match path {
            "/me" => Reply::json(200, r#"{"id":"sp_user_1","display_name":"Miku"}"#),
            "/me/playlists" => {
                if offset == 0 {
                    Reply::json(
                        200,
                        &json!({
                            "items": [
                                {
                                    "id": "pl_big_1234567",
                                    "name": "Big Mix",
                                    "tracks": { "total": 120 },
                                    "images": [{ "url": "https://img/p1.jpg" }]
                                }
                            ],
                            "total": 2,
                            "next": "https://api.spotify.com/v1/me/playlists?offset=1"
                        })
                        .to_string(),
                    )
                } else {
                    Reply::json(
                        200,
                        &json!({
                            "items": [
                                {
                                    "id": "pl_second_7890",
                                    "name": "Night",
                                    "tracks": { "total": 5 },
                                    "images": []
                                }
                            ],
                            "total": 2,
                            "next": null
                        })
                        .to_string(),
                    )
                }
            }
            "/me/tracks" => {
                let total = 125usize;
                let end = (offset + 50).min(total);
                let items: Vec<Value> = (offset..end)
                    .map(|i| {
                        json!({
                            "track": {
                                "name": format!("Like {i}"),
                                "duration_ms": 180_000,
                                "artists": [{ "name": format!("Artist {i}") }]
                            }
                        })
                    })
                    .collect();
                let next = (end < total).then(|| format!("https://api.spotify.com/v1/me/tracks?offset={end}"));
                Reply::json(
                    200,
                    &json!({ "items": items, "total": total, "next": next }).to_string(),
                )
            }
            "/playlists/pl_big_1234567" => {
                let items: Vec<Value> = (0..100)
                    .map(|i| {
                        json!({
                            "track": {
                                "name": format!("Song {i}"),
                                "duration_ms": 200_000,
                                "artists": [{ "name": "DJ" }]
                            }
                        })
                    })
                    .collect();
                Reply::json(
                    200,
                    &json!({
                        "name": "Big Mix",
                        "tracks": {
                            "items": items,
                            "total": 120,
                            "next": "https://api.spotify.com/v1/playlists/pl_big_1234567/tracks?offset=100"
                        }
                    })
                    .to_string(),
                )
            }
            "/playlists/pl_big_1234567/tracks" => {
                let end = (offset + 100).min(120);
                let items: Vec<Value> = (offset..end)
                    .map(|i| {
                        json!({
                            "track": {
                                "name": format!("Song {i}"),
                                "duration_ms": 200_000,
                                "artists": [{ "name": "DJ" }]
                            }
                        })
                    })
                    .collect();
                Reply::json(
                    200,
                    &json!({ "items": items, "total": 120, "next": null }).to_string(),
                )
            }
            "/albums/4aawyAB9vmqN3uQ7FjRGTy" => Reply::json(
                200,
                &json!({
                    "name": "Double Album",
                    "tracks": {
                        "items": [{ "name": "Intro", "duration_ms": 90_000, "artists": [{ "name": "Band" }] }],
                        "total": 2,
                        "next": "https://api.spotify.com/v1/albums/4aawyAB9vmqN3uQ7FjRGTy/tracks?offset=1"
                    }
                })
                .to_string(),
            ),
            "/albums/4aawyAB9vmqN3uQ7FjRGTy/tracks" => Reply::json(
                200,
                &json!({
                    "items": [{ "name": "Outro", "duration_ms": 110_000, "artists": [{ "name": "Band" }] }],
                    "total": 2,
                    "next": null
                })
                .to_string(),
            ),
            _ => Reply::json(404, r#"{"error":{"status":404}}"#),
        }
    })
    .await;

    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            spotify_api: spotify_api.base.clone(),
            ..Endpoints::default()
        },
    ))
    .await;

    let lib = rig
        .app
        .dispatch(
            "import.spotify_library",
            json!({ "token": format!("https://cb/#access_token={secret}&token_type=Bearer") }),
        )
        .await
        .unwrap();
    assert_eq!(lib["owner"], "sp_user_1");
    assert_eq!(lib["display_name"], "Miku");
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 2);
    assert_eq!(lib["playlists"][0]["track_count"], 120);
    assert_eq!(lib["playlists"][1]["title"], "Night");

    rig.app
        .dispatch("import.start", json!({ "kind": "spotify_likes" }))
        .await
        .unwrap();
    let likes_review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(likes_review["row_count"], 125);
    assert_eq!(likes_review["kind"], "spotify_likes");
    assert_eq!(likes_review["destination"]["name"], "Spotify");
    assert_eq!(likes_review["progress"]["partial"], false);

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "spotify_playlist", "playlist": "pl_big_1234567" }),
        )
        .await
        .unwrap();
    let pl_review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(pl_review["title"], "Big Mix");
    assert_eq!(pl_review["row_count"], 120);
    assert_eq!(pl_review["progress"]["partial"], false);

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "link",
                "url": "https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy"
            }),
        )
        .await
        .unwrap();
    let album_review = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(album_review["title"], "Double Album");
    assert_eq!(album_review["row_count"], 2);

    rig.import.flush().await.unwrap();
    let slices_dump = serde_json::to_string(&json!([
        slice(&rig.app, STATE_KEY),
        slice(&rig.app, HISTORY_KEY),
        slice(&rig.app, SYNC_KEY),
    ]))
    .unwrap();
    assert!(!slices_dump.contains(secret));
    let session_file =
        fs::read_to_string(rig.dir.path().join("state/import_session.json")).unwrap();
    assert!(!session_file.contains(secret));
    let req = ImportRequest::SpotifyLikes {
        token: Some(secret.to_string()),
    };
    assert!(!format!("{req:?}").contains(secret));
}

#[tokio::test]
async fn spotify_401_404_and_embed_fallback_without_token() {
    let api = match_api().await;
    let spotify_api = Server::start(|hit| {
        if hit.header("authorization") == Some("Bearer bad-token") {
            return Reply::json(401, r#"{"error":{"status":401}}"#);
        }
        Reply::json(404, r#"{"error":{"status":404}}"#)
    })
    .await;
    let spotify_embed = Server::start(|hit| {
        if hit.path == "/embed/playlist/37i9dQZF1DXcBWIGoYBM5M" {
            return Reply::html(
                200,
                r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Embed Mix","trackList":[{"title":"Gravity","subtitle":"Boris Brejcha","duration":215000}]}}}}}}</script></html>"#,
            );
        }
        Reply::json(404, "{}")
    })
    .await;

    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            spotify: spotify_embed.base.clone(),
            spotify_api: spotify_api.base.clone(),
            ..Endpoints::default()
        },
    ))
    .await;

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
    assert_eq!(review["title"], "Embed Mix");
    assert_eq!(
        spotify_embed.count("/embed/playlist/37i9dQZF1DXcBWIGoYBM5M"),
        1
    );

    let err = rig
        .app
        .dispatch(
            "import.spotify_library",
            json!({ "token": "Bearer bad-token" }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, "spotify_token_invalid");

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "spotify_likes", "token": "Bearer bad-token" }),
        )
        .await
        .unwrap();
    let failed = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(failed["failure"]["action"], "reconnect");
    assert_eq!(failed["failure"]["status"], 401);

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "spotify_playlist",
                "playlist": "missing1234567",
                "token": "Bearer valid-token"
            }),
        )
        .await
        .unwrap();
    let not_found = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(not_found["failure"]["code"], "source_not_found");
    assert_eq!(not_found["failure"]["status"], 404);
}

#[tokio::test]
async fn vk_token_library_likes_playlist_pagination_and_errors() {
    let secret = "vk1.a.SUPER_SECRET_VK_TOKEN_777";
    let api = match_api().await;
    let rate_limit_once = Arc::new(AtomicUsize::new(0));
    let rl_ref = rate_limit_once.clone();

    let vk = Server::start(move |hit| {
        let form = parse_form(&hit.body);
        let token = form.get("access_token").map(String::as_str).unwrap_or("");
        if token == "expired-5" {
            return Reply::json(
                200,
                r#"{"error":{"error_code":5,"error_msg":"User authorization failed"}}"#,
            );
        }
        if token == "expired-1114" {
            return Reply::json(
                200,
                r#"{"error":{"error_code":1114,"error_msg":"Anonymous token has expired"}}"#,
            );
        }
        if token != secret {
            return Reply::json(401, "{}");
        }
        let offset: usize = form.get("offset").and_then(|v| v.parse().ok()).unwrap_or(0);
        match hit.path.as_str() {
            "/users.get" => Reply::json(
                200,
                r#"{"response":[{"id":777,"first_name":"Ivan","last_name":"Petrov"}]}"#,
            ),
            "/audio.getPlaylists" => {
                if offset == 0 {
                    let mut items: Vec<Value> = (0..100)
                        .map(|i| {
                            json!({
                                "id": i + 1,
                                "owner_id": 777,
                                "title": format!("VK List {i}"),
                                "count": 10,
                                "access_key": format!("k{i}")
                            })
                        })
                        .collect();
                    items[0] = json!({
                        "id": 55,
                        "owner_id": -2000123456,
                        "title": "Road Trip",
                        "count": 2,
                        "access_key": "acc_secret_55"
                    });
                    Reply::json(200, &json!({ "response": { "count": 101, "items": items } }).to_string())
                } else {
                    Reply::json(
                        200,
                        &json!({
                            "response": {
                                "count": 101,
                                "items": [{ "id": 101, "owner_id": 777, "title": "Last List", "count": 3 }]
                            }
                        })
                        .to_string(),
                    )
                }
            }
            "/audio.getPlaylistById" => {
                assert_eq!(form.get("owner_id").map(String::as_str), Some("-2000123456"));
                assert_eq!(form.get("playlist_id").map(String::as_str), Some("55"));
                assert_eq!(form.get("access_key").map(String::as_str), Some("acc_secret_55"));
                Reply::json(200, r#"{"response":{"title":"Road Trip"}}"#)
            }
            "/audio.get" => {
                if form.get("album_id").map(String::as_str) == Some("999") {
                    return Reply::json(
                        200,
                        r#"{"error":{"error_code":15,"error_msg":"Access denied"}}"#,
                    );
                }
                if form.get("album_id").map(String::as_str) == Some("55") {
                    assert_eq!(form.get("owner_id").map(String::as_str), Some("-2000123456"));
                    assert_eq!(form.get("access_key").map(String::as_str), Some("acc_secret_55"));
                    return Reply::json(
                        200,
                        &json!({
                            "response": {
                                "count": 2,
                                "items": [
                                    { "artist": "Moby", "title": "Porcelain", "duration": 241 },
                                    { "artist": "Daft Punk", "title": "Veridis Quo", "duration": 344 }
                                ]
                            }
                        })
                        .to_string(),
                    );
                }
                if offset == 0 && rl_ref.fetch_add(1, Ordering::SeqCst) == 0 {
                    return Reply::json(
                        200,
                        r#"{"error":{"error_code":6,"error_msg":"Too many requests per second"}}"#,
                    );
                }
                let total = 205usize;
                let end = (offset + 200).min(total);
                let items: Vec<Value> = (offset..end)
                    .map(|i| {
                        json!({
                            "artist": format!("VK Artist {i}"),
                            "title": format!("VK Track {i}"),
                            "duration": 180
                        })
                    })
                    .collect();
                Reply::json(
                    200,
                    &json!({ "response": { "count": total, "items": items } }).to_string(),
                )
            }
            _ => Reply::json(404, "{}"),
        }
    })
    .await;

    let rig = build_rig(RigSpec::with_api(
        api.base.clone(),
        Endpoints {
            vk: vk.base.clone(),
            ..Endpoints::default()
        },
    ))
    .await;

    let lib = rig
        .app
        .dispatch(
            "import.vk_library",
            json!({
                "token": format!("https://oauth.vk.com/blank.html#access_token={secret}&expires_in=0&user_id=777")
            }),
        )
        .await
        .unwrap();
    assert_eq!(lib["owner_id"], 777);
    assert_eq!(lib["display_name"], "Ivan Petrov");
    assert_eq!(lib["playlists"].as_array().unwrap().len(), 101);
    assert_eq!(lib["playlists"][0]["owner_id"], -2000123456);
    assert_eq!(lib["playlists"][0]["access_key"], "acc_secret_55");

    rig.app
        .dispatch("import.start", json!({ "kind": "vk_likes" }))
        .await
        .unwrap();
    let likes = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(likes["row_count"], 205);
    assert_eq!(likes["kind"], "vk_likes");
    assert_eq!(likes["destination"]["name"], "VK Music");

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "vk_playlist",
                "owner_id": -2000123456,
                "playlist_id": 55,
                "access_key": "acc_secret_55"
            }),
        )
        .await
        .unwrap();
    let pl = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "review").await;
    assert_eq!(pl["title"], "Road Trip");
    assert_eq!(pl["row_count"], 2);

    let err5 = rig
        .app
        .dispatch("import.vk_library", json!({ "token": "expired-5" }))
        .await
        .unwrap_err();
    assert_eq!(err5.code, "vk_token_invalid");

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({ "kind": "vk_likes", "token": "expired-1114" }),
        )
        .await
        .unwrap();
    let err1114 = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(err1114["failure"]["action"], "reconnect");
    assert_eq!(err1114["failure"]["status"], 401);

    rig.app
        .dispatch("import.discard", Value::Null)
        .await
        .unwrap();
    rig.app
        .dispatch(
            "import.start",
            json!({
                "kind": "vk_playlist",
                "token": secret,
                "owner_id": 777,
                "playlist_id": 999
            }),
        )
        .await
        .unwrap();
    let denied = wait_slice(&rig.app, STATE_KEY, |v| v["phase"] == "error").await;
    assert_eq!(denied["failure"]["code"], "source_not_found");

    let req = ImportRequest::VkPlaylist {
        token: Some(secret.to_string()),
        owner_id: -2000123456,
        playlist_id: 55,
        access_key: Some("acc_secret_55".to_string()),
        title: None,
    };
    let debug = format!("{req:?}");
    assert!(!debug.contains(secret));
    assert!(!debug.contains("acc_secret_55"));
}
