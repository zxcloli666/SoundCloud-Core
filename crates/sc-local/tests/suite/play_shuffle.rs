use crate::common;

use std::collections::HashSet;
use std::fs;
use std::sync::Arc;

use sc_api::Api;
use sc_api::testing::{endpoints, net};
use sc_app::{Config, Ports};
use sc_local::{Deps, local_urn, track_id_for_path};
use sc_player::{QUEUE_KEY, Timing};
use sc_store::Store;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shuffle_plays_playable_tracks_and_respects_missing_and_target() {
    let dir = tempfile::tempdir().unwrap();
    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let mut paths = Vec::new();
    for i in 0..8 {
        let p = music.join(format!("song-{i}.wav"));
        fs::write(&p, common::wav_bytes(0.5)).unwrap();
        paths.push(p);
    }

    let picker = sc_app::testing::ScriptedPicker::default();
    let opener = common::RecordingOpener::default();
    let ports = Ports {
        window: Arc::new(common::TestWindow),
        opener: Arc::new(opener),
        picker: Arc::new(picker),
    };
    let config = Config {
        version: "0.1.0-test".into(),
        data_dir: dir.path().join("data"),
        cache_dir: dir.path().join("cache"),
    };
    let mut builder = sc_app::App::builder(config, tokio::runtime::Handle::current(), ports);
    let store = Store::new(dir.path().join("store"), tokio::runtime::Handle::current());
    let net = net(dir.path());
    let closed = "http://127.0.0.1:1";
    let api = Api::new(net, endpoints(closed, closed, closed));
    let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let local = sc_local::register(
        &mut builder,
        &store,
        Deps {
            player: Some(player),
            check_on_start: false,
            ..Deps::default()
        },
    )
    .unwrap();
    let app = builder.build();

    local.import_paths(paths.clone()).await.unwrap();
    fs::remove_file(&paths[7]).unwrap();
    local.check_missing().await;
    let missing_urn = local_urn(&track_id_for_path(&paths[7]));
    let expected: HashSet<String> = paths[..7]
        .iter()
        .map(|p| local_urn(&track_id_for_path(p)))
        .collect();

    app.dispatch("local.play", json!({ "scope": "view", "shuffle": true }))
        .await
        .unwrap();
    let queue_slice = common::slice(&app, QUEUE_KEY);
    let urns: Vec<String> = queue_slice["tracks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect();
    assert_eq!(urns.len(), 7);
    assert!(!urns.contains(&missing_urn));
    assert_eq!(urns.iter().cloned().collect::<HashSet<_>>(), expected);

    let target = local_urn(&track_id_for_path(&paths[3]));
    app.dispatch(
        "local.play",
        json!({ "id": target, "scope": "view", "shuffle": true }),
    )
    .await
    .unwrap();
    let queue_slice = common::slice(&app, QUEUE_KEY);
    let first = queue_slice["tracks"][0].as_str().unwrap();
    assert_eq!(first, target);
}
