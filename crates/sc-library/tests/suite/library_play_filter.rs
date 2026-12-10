use crate::common;

use common::{Script, get, ok, rig, settle, track_json, urn};
use sc_library::{Library, ListKey};
use serde_json::{Value, json};

fn tagged_track(id: i64, title: &str, artist: &str, genre: &str, access: Option<&str>) -> Value {
    let mut track = track_json(id);
    track["title"] = json!(title);
    track["genre"] = json!(genre);
    track["user"]["username"] = json!(artist);
    if let Some(a) = access {
        track["access"] = json!(a);
    }
    track
}

fn playlist_json(id: i64, title: &str, owner: &str, genre: &str, ptype: Option<&str>) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:playlists:{id}"),
        "title": title,
        "genre": genre,
        "playlist_type": ptype,
        "track_count": 3,
        "user": { "id": id + 100, "urn": format!("soundcloud:users:{}", id + 100), "username": owner }
    })
}

fn user_json(id: i64, username: &str, full_name: &str) -> Value {
    json!({
        "id": id,
        "urn": format!("soundcloud:users:{id}"),
        "username": username,
        "full_name": full_name,
        "followers_count": 42
    })
}

#[tokio::test]
async fn filter_supports_tracks_playlists_users_and_genres() {
    let likes = json!({
        "collection": [
            tagged_track(1, "Nightcall", "Kavinsky", "Synthwave", None),
            tagged_track(2, "Archangel", "Burial", "Dubstep", None),
        ],
        "has_more": false
    });
    let playlists = json!({
        "collection": [
            playlist_json(10, "Late Night Drive", "Loli", "Synthwave", None),
            playlist_json(11, "Rainy Study", "Mina", "Ambient", Some("album")),
        ],
        "has_more": false
    });
    let followings = json!({
        "collection": [
            user_json(20, "kavinsky", "Vincent Belorgey"),
            user_json(21, "burial", "William Bevan"),
        ],
        "has_more": false
    });
    let script = Script::default()
        .on("/me/likes/tracks", [ok(&likes.to_string())])
        .on("/me/playlists", [ok(&playlists.to_string())])
        .on("/me/followings", [ok(&followings.to_string())]);
    let rig = rig(script).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    lib.open(ListKey::Likes);
    lib.open(ListKey::MyPlaylists);
    lib.open(ListKey::Followings);
    settle("lists loaded", || {
        !lib.filter(&ListKey::Likes, "").is_empty()
            && !lib.filter(&ListKey::MyPlaylists, "").is_empty()
            && !lib.filter(&ListKey::Followings, "").is_empty()
    })
    .await;

    assert_eq!(lib.filter(&ListKey::Likes, "kavinsky"), vec![urn(1)]);
    assert_eq!(
        lib.filter(&ListKey::MyPlaylists, "rainy"),
        vec!["soundcloud:playlists:11".to_owned()]
    );
    assert_eq!(
        lib.filter(&ListKey::Followings, "bevan"),
        vec!["soundcloud:users:21".to_owned()]
    );
    assert_eq!(lib.filter_genre(&ListKey::Likes, "Synthwave"), vec![urn(1)]);
    assert_eq!(
        lib.filter_genre(&ListKey::MyPlaylists, "Ambient"),
        vec!["soundcloud:playlists:11".to_owned()]
    );
}

#[tokio::test]
async fn play_filtered_and_dislikes_and_ordered_play_soundcloud_flagged_tracks_too() {
    let likes = json!({
        "collection": [
            tagged_track(1, "Nightcall", "Kavinsky", "Synthwave", None),
            tagged_track(2, "Preview Cut", "Kavinsky", "Synthwave", Some("preview")),
            tagged_track(3, "Resonance", "HOME", "Synthwave", None),
            tagged_track(4, "Archangel", "Burial", "Dubstep", None),
        ],
        "has_more": false
    });
    let dislikes = json!({
        "collection": [
            tagged_track(5, "Skip One", "Art A", "Pop", None),
            tagged_track(6, "Skip Two", "Art B", "Pop", None),
        ]
    });
    let pl_tracks = json!({
        "collection": [
            tagged_track(7, "Pl Track 1", "A", "Electronic", None),
            tagged_track(8, "Pl Preview", "B", "Electronic", Some("preview")),
            tagged_track(9, "Pl Track 2", "C", "Electronic", None),
        ],
        "has_more": false
    });
    let script = Script::default()
        .on("/me/likes/tracks", [ok(&likes.to_string())])
        .on("/dislikes", [ok(&dislikes.to_string())])
        .on(
            "/playlists/soundcloud%3Aplaylists%3A50/tracks",
            [ok(&pl_tracks.to_string())],
        );
    let rig = rig(script).await;
    rig.sign_in().await;

    let lib = rig.app.state::<Library>().clone();
    lib.open(ListKey::Likes);
    lib.open(ListKey::Dislikes);
    settle("likes and dislikes loaded", || {
        lib.filter(&ListKey::Likes, "").len() == 4 && lib.filter(&ListKey::Dislikes, "").len() == 2
    })
    .await;

    assert!(
        lib.play_filtered(
            &ListKey::Likes,
            None,
            Some("Synthwave"),
            Some(&urn(3)),
            false
        )
        .await
    );
    let queue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(queue["tracks"], json!([urn(1), urn(2), urn(3)]));
    assert!(queue["context"].is_null());

    assert!(
        !lib.play_filtered(&ListKey::Likes, Some("nomatch"), None, None, true)
            .await
    );
    assert_eq!(get(&rig.app, "player.queue").unwrap()["shuffle"], false);

    assert!(lib.play(&ListKey::Likes, None, true).await);
    assert_eq!(get(&rig.app, "player.queue").unwrap()["shuffle"], true);
    assert_eq!(
        get(&rig.app, "player.queue").unwrap()["context"]["kind"],
        "likes"
    );

    assert!(lib.play_ordered(&ListKey::Likes, Some("Dubstep")).await);
    assert_eq!(get(&rig.app, "player.queue").unwrap()["shuffle"], false);
    assert_eq!(
        get(&rig.app, "player.queue").unwrap()["tracks"],
        json!([urn(4)])
    );

    assert!(lib.play(&ListKey::Dislikes, Some(&urn(5)), false).await);
    let dqueue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(dqueue["tracks"], json!([urn(5)]));
    assert!(dqueue["context"].is_null());

    let pl_key = ListKey::PlaylistTracks {
        urn: "soundcloud:playlists:50".into(),
    };
    assert!(lib.play(&pl_key, None, false).await);
    let pqueue = get(&rig.app, "player.queue").unwrap();
    assert_eq!(pqueue["tracks"], json!([urn(7), urn(8), urn(9)]));
    assert_eq!(pqueue["context"]["kind"], "playlist");
}
