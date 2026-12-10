use crate::common;

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use common::{
    ME, ME_JSON, Script, TestNotifier, TestOpener, get, ok, page, settle, timing, track, tracks,
};
use sc_api::Api;
use sc_api::testing::{Server, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Config, PortError, Ports, Window};
use sc_cache::{Bases, Prefs};
use sc_library::{BlockKind, BlockedArtist, Deps, Library};
use sc_store::Store;
use serde_json::{Value, json};
use tokio::sync::watch;

struct StubWindow;

impl Window for StubWindow {
    fn minimize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn toggle_maximize(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn close(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn start_drag(&self) -> Result<(), PortError> {
        Ok(())
    }
    fn set_fullscreen(&self, _: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

struct Instance {
    app: App,
    library: Library,
    player: sc_player::Player,
    auth: sc_auth::Auth,
    _server: Server,
    _prefs: watch::Sender<Prefs>,
}

async fn boot(root: &Path, script: Script) -> Instance {
    let script = script
        .on("/me", [ok(ME_JSON)])
        .fallback("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let server = script.serve().await;
    let status = Server::closed().await;
    let handle = tokio::runtime::Handle::current();
    let net_handle = net(root);
    let api = Api::new(
        net_handle.clone(),
        endpoints(&server.base, &server.base, &status),
    );
    let store =
        Store::new(root.join("state"), handle.clone()).with_throttle(Duration::from_millis(10));
    let mut builder = App::builder(
        Config {
            version: "0.0.0".to_string(),
            data_dir: root.join("data"),
            cache_dir: root.join("cache"),
        },
        handle,
        Ports {
            window: Arc::new(StubWindow),
            opener: Arc::new(TestOpener::default()),
            picker: Arc::new(ScriptedPicker::default()),
        },
    );
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    sc_api::register(&mut builder, &store, &api).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player =
        sc_player::register(&mut builder, &store, &api, sc_player::Timing::default()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        sc_cache::Deps {
            net: net_handle,
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: Bases {
                api: server.base.clone(),
                api_star: server.base.clone(),
                stream: status.clone(),
                stream_star: status.clone(),
                storage: status.clone(),
                storage_star: status,
            },
            roots: None,
            transcoder: None,
            decryptor: None,
            prefs: prefs_rx,
            playing: player.playing(),
        },
    )
    .unwrap();
    let library = sc_library::register(
        &mut builder,
        Deps {
            store,
            api,
            auth: auth.clone(),
            player: player.clone(),
            settings,
            cache,
            timing: timing(),
            notifier: Some(Arc::new(TestNotifier::default())),
        },
    )
    .unwrap();
    Instance {
        app: builder.build(),
        library,
        player,
        auth,
        _server: server,
        _prefs: prefs,
    }
}

async fn wait_disk_json(path: &Path, ready: impl Fn(&Value) -> bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(raw) = fs::read(path)
            && let Ok(doc) = serde_json::from_slice::<Value>(&raw)
            && ready(&doc)
        {
            return doc;
        }
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {}",
            path.display()
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[tokio::test]
async fn blocked_artists_persist_to_state_blocked_json_and_reload_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let legacy = json!({
        "state": {
            "owner": ME,
            "entries": [{
                "kind": "user",
                "id": "2",
                "name": "artist 2",
                "avatar_url": null,
                "sc_user_ids": []
            }]
        },
        "version": 1
    });
    fs::write(
        data.join("sc-blocked-artists.json"),
        serde_json::to_vec(&legacy).unwrap(),
    )
    .unwrap();

    let blocked_file = dir.path().join("state/blocked.json");
    {
        let first = boot(
            dir.path(),
            Script::default()
                .on("/blocked-artists", [page([], false)])
                .on(
                    "PUT /blocked-artists/user/5",
                    [ok(r#"{"kind":"user","id":"5","name":"artist 5","avatar_url":null,"sc_user_ids":[]}"#)],
                ),
        )
        .await;
        let initial = get(&first.app, "library.blocked").unwrap();
        assert_eq!(initial.as_array().unwrap().len(), 1);
        assert_eq!(initial[0]["id"], "2");

        let persisted_legacy = wait_disk_json(&blocked_file, |doc| {
            doc["value"]["entries"]
                .as_array()
                .is_some_and(|list| list.iter().any(|entry| entry["id"] == "2"))
        })
        .await;
        assert_eq!(persisted_legacy["version"], 1);
        assert_eq!(persisted_legacy["value"]["owner"], ME);

        first.auth.set_session("t").await.unwrap();
        let app = first.app.clone();
        settle("me", move || common::has(&app, &format!("user:{ME}"))).await;

        assert!(
            first
                .library
                .block(BlockedArtist {
                    kind: BlockKind::User,
                    id: "5".into(),
                    name: "artist 5".into(),
                    avatar_url: None,
                    sc_user_ids: Vec::new(),
                    created_at: None,
                })
                .await
        );
        wait_disk_json(&blocked_file, |doc| {
            doc["value"]["entries"]
                .as_array()
                .is_some_and(|list| list.iter().any(|entry| entry["id"] == "5"))
        })
        .await;
    }

    fs::remove_file(data.join("sc-blocked-artists.json")).unwrap();

    let restarted = boot(dir.path(), Script::default()).await;
    let reloaded = get(&restarted.app, "library.blocked").unwrap();
    assert!(
        reloaded
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["id"] == "5")
    );
    assert!(restarted.library.hides(&track(5)));
    restarted.player.play(track(4), Some(tracks(4..=6)), None);
    restarted.player.next();
    assert_eq!(common::current(&restarted.player), Some(6));
}
