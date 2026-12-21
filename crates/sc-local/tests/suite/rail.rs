use crate::common;

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{endpoints, net};
use sc_app::{App, Config, Ports};
use sc_local::{Deps, LIBRARY_KEY, TRACK_FAMILY, VIEW_KEY, local_urn, track_id_for_path};
use sc_player::Timing;
use sc_store::Store;
use serde_json::json;

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rail_play_queues_full_library_order_and_language_updates_player_queue() {
    let dir = tempfile::tempdir().unwrap();
    let api = Api::new(
        net(dir.path()),
        endpoints(
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
            "http://127.0.0.1:1",
        ),
    );
    let handle = tokio::runtime::Handle::current();
    let store = Store::new(dir.path().join("state"), handle.clone())
        .with_throttle(Duration::from_millis(10));
    let ports = Ports {
        window: Arc::new(common::TestWindow),
        opener: Arc::new(common::RecordingOpener::default()),
        picker: Arc::new(sc_app::testing::ScriptedPicker::default()),
    };
    let config = Config {
        version: "0.1.0-test".to_string(),
        data_dir: dir.path().join("data"),
        cache_dir: dir.path().join("cache"),
    };

    let mut builder = App::builder(config, handle, ports);
    sc_settings::register(&mut builder, &store, None).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, Timing::default()).unwrap();
    let local = sc_local::register(
        &mut builder,
        &store,
        Deps {
            player: Some(player.clone()),
            check_on_start: false,
            ..Deps::default()
        },
    )
    .unwrap();
    let app = builder.build();

    let music = dir.path().join("music");
    fs::create_dir_all(&music).unwrap();
    let mut paths = Vec::new();
    for i in 0..16 {
        let p = music.join(format!("track_{i:02}.wav"));
        fs::write(&p, common::wav_bytes(1.0)).unwrap();
        paths.push(p);
    }
    local.import_paths(vec![music]).await.unwrap();

    let lib = common::slice(&app, LIBRARY_KEY);
    assert_eq!(lib["count"], 16);
    assert_eq!(lib["rail_urns"].as_array().unwrap().len(), 14);

    app.dispatch("local.set_query", json!({ "query": "no-such-track" }))
        .await
        .unwrap();
    assert_eq!(common::slice(&app, VIEW_KEY)["items"], json!([]));

    let third_id = track_id_for_path(&paths[2]);
    let third_urn = local_urn(&third_id);
    app.dispatch("local.play", json!({ "id": third_id, "scope": "library" }))
        .await
        .unwrap();

    let queue = player.tracks();
    assert_eq!(queue.len(), 16);
    assert_eq!(player.current().unwrap().urn, third_urn);
    assert_eq!(player.current().unwrap().user.username, "Unknown artist");

    app.dispatch("settings.patch", json!({ "language": "ru" }))
        .await
        .unwrap();
    common::wait_slice(&app, &format!("{TRACK_FAMILY}{third_urn}"), |v| {
        v["track"]["user"]["username"] == "Неизвестный исполнитель"
    })
    .await;
    tokio::time::timeout(Duration::from_secs(5), async {
        while player
            .current()
            .is_none_or(|t| t.user.username != "Неизвестный исполнитель")
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("player current track must refresh on language change");
    assert_eq!(
        player.current().unwrap().user.username,
        "Неизвестный исполнитель"
    );
}
