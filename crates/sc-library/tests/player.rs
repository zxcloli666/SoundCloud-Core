mod common;

use std::fs;

use common::{
    Script, encoded, get, keys, page, paged, rig, rig_with, settle, timing, track, track_json,
    tracks, urn,
};
use sc_library::ListKey;
use serde_json::{Value, json};

fn family(ids: &[i64]) -> Vec<String> {
    let mut keys: Vec<String> = ids.iter().map(|id| format!("track:{}", urn(*id))).collect();
    keys.sort();
    keys
}

#[tokio::test]
async fn the_track_family_follows_the_queue() {
    let rig = rig(Script::default()).await;
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    let app = rig.app.clone();
    settle("queued", move || keys(&app, "track:") == family(&[1, 2, 3])).await;
    rig.player.remove(2);
    let app = rig.app.clone();
    settle("removed", move || keys(&app, "track:") == family(&[1, 2])).await;
    rig.player.set_queue(tracks([4]));
    let app = rig.app.clone();
    settle("replaced", move || keys(&app, "track:") == family(&[1, 4])).await;
    let mut renamed = track(4);
    renamed.title = "renamed".into();
    rig.player.replace_track(renamed);
    let app = rig.app.clone();
    let key = format!("track:{}", urn(4));
    settle("renamed", move || {
        get(&app, &key).unwrap()["title"] == "renamed"
    })
    .await;
    rig.player.clear();
    let app = rig.app.clone();
    settle("cleared", move || keys(&app, "track:") == family(&[1])).await;
    rig.player.undo_clear();
    let app = rig.app.clone();
    settle("restored", move || keys(&app, "track:") == family(&[1, 4])).await;
}

#[tokio::test]
async fn a_fresh_server_copy_reaches_the_player_and_a_listed_track_outlives_the_queue() {
    let mut fresh = track_json(1);
    fresh["title"] = json!("fresh");
    let user = "soundcloud:users:1";
    let rig = rig(Script::default().on(
        &format!("/users/{}/tracks", encoded(user)),
        [paged(vec![fresh], false, Value::Null)],
    ))
    .await;
    rig.sign_in().await;
    rig.player.play(track(1), Some(tracks(1..=2)), None);
    let list = rig.library.open(ListKey::UserTracks { urn: user.into() });
    let player = rig.player.clone();
    settle("player copy", move || {
        player
            .tracks()
            .first()
            .is_some_and(|track| track.title == "fresh")
    })
    .await;
    assert!(get(&rig.app, &list).is_some());
    rig.player.set_queue(tracks([3]));
    rig.player.play(track(3), None, None);
    let app = rig.app.clone();
    settle("queue left", move || {
        keys(&app, "track:") == family(&[1, 3])
    })
    .await;
    assert_eq!(
        get(&rig.app, &format!("track:{}", urn(1))).unwrap()["title"],
        "fresh"
    );
}

#[tokio::test]
async fn the_old_blocklist_is_imported_and_hides_tracks_at_start() {
    let old = r#"{"state":{"owner":"soundcloud:users:7","entries":[
        {"kind":"user","id":"2","name":"artist 2","avatar_url":null,"sc_user_ids":[]}
    ]},"version":1}"#;
    let rig = rig_with(
        Script::default().on("/blocked-artists", [page([], false)]),
        timing(),
        |data| {
            fs::create_dir_all(data).unwrap();
            fs::write(data.join("sc-blocked-artists.json"), old).unwrap();
        },
    )
    .await;
    let blocked = get(&rig.app, "library.blocked").unwrap();
    assert_eq!(blocked[0]["id"], "2");
    assert_eq!(blocked[0]["scUserIds"], json!([]));
    assert!(rig.library.hides(&track(2)));
    rig.player.play(track(1), Some(tracks(1..=3)), None);
    rig.player.next();
    assert_eq!(common::current(&rig.player), Some(3));
}
