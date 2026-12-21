use crate::common;

use std::future::Future;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use common::{ME, ME_JSON, Script, TestNotifier, ok, rig_in, settle, timing, track_json, urn};
use sc_api::Api;
use sc_api::testing::{Gate, Reply, Server, app_builder_with, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{Change, WINDOW_KEY, WindowState};
use sc_cache::{Bases, Prefs};
use sc_library::{Deps, RELEASES_EVENT, RELEASES_OPEN_EVENT, Timing};
use sc_notify::{BODY_MAX_CHARS, Notifier, SoundKind};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::watch;

const DEADLINE: Duration = Duration::from_secs(30);

fn run_in_temp<F, Fut>(f: F)
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = ()>,
{
    let dir = TempDir::new().unwrap();
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    rt.block_on(f(dir.path().to_path_buf()));
    drop(rt);
}

fn release_page(tracks: &[(&str, i64)]) -> Reply {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let created = chrono::DateTime::from_timestamp_millis(now - 3_600_000)
        .unwrap()
        .to_rfc3339();
    let collection: Vec<Value> = tracks
        .iter()
        .map(|(artist, id)| {
            let mut track = track_json(*id);
            track["created_at"] = json!(created);
            track["user"]["username"] = json!(artist);
            track
        })
        .collect();
    ok(&json!({ "collection": collection, "has_more": false }).to_string())
}

fn fast_timing(open_window: Duration) -> Timing {
    Timing {
        release_first: Duration::from_millis(40),
        release_every: Duration::from_millis(80),
        release_open_window: open_window,
        ..timing()
    }
}

async fn wait_event(rx: &mut Receiver<Change>, expected: &str) -> Value {
    tokio::time::timeout(DEADLINE, async {
        loop {
            if let Ok(Change::Event(event)) = rx.recv().await
                && &*event.name == expected
            {
                return Value::clone(&event.payload);
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("event {expected} never arrived"))
}

async fn wait_window_focused(rx: &mut Receiver<Change>, focused: bool) {
    tokio::time::timeout(DEADLINE, async {
        loop {
            if let Ok(Change::Slice(slice)) = rx.recv().await
                && &*slice.key == WINDOW_KEY
                && slice.value["focused"] == focused
            {
                return;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("window focused={focused} never arrived"))
}

fn set_focused(app: &sc_app::App, focused: bool) {
    app.window().set(WindowState {
        visible: true,
        focused,
        fullscreen: false,
    });
}

#[test]
fn unfocused_alert_sanitizes_body_and_focus_emits_notice_once() {
    run_in_temp(|root| async move {
        let long_artist = format!("Bad\n\t\x07Artist {}", "x".repeat(220));
        let script = Script::default()
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [
                    release_page(&[("Artist 1", 1)]),
                    release_page(&[("Artist 1", 1), (&long_artist, 2)]),
                ],
            );
        let rig = rig_in(&root, script, fast_timing(Duration::from_secs(300))).await;
        let mut rx = rig.app.store().bus().subscribe();
        rig.sign_in().await;

        let alerts = rig.notifier.wait("release alert", 1).await;
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].id, "releases:1");
        assert_eq!(alerts[0].title.as_deref(), Some("New releases"));
        assert_eq!(alerts[0].sound, SoundKind::Default);
        assert_eq!(alerts[0].group.as_deref(), Some("releases"));
        assert!(!alerts[0].body.chars().any(|ch| ch.is_control()));
        assert!(alerts[0].body.starts_with("1 new release: Bad Artist "));
        assert_eq!(alerts[0].body.chars().count(), BODY_MAX_CHARS);
        assert!(alerts[0].body.ends_with('…'));

        set_focused(&rig.app, true);
        let notice = wait_event(&mut rx, "library.notice").await;
        assert_eq!(
            notice,
            json!({
                "kind": "releases_ready",
                "body": alerts[0].body,
                "open_label": "Open",
            })
        );

        set_focused(&rig.app, false);
        wait_window_focused(&mut rx, false).await;
        set_focused(&rig.app, true);
        wait_window_focused(&mut rx, true).await;
        let ts = rig.app.typescript();
        assert!(ts.contains("\"library.releases_open\": null;"));
        assert!(ts.contains("releases_ready"));
        assert!(ts.contains("open_label"));
        assert!(common::notices(&mut rx).is_empty());
    });
}

#[test]
fn focused_window_suppresses_os_alert_but_updates_seen_and_emits_event() {
    run_in_temp(|root| async move {
        let script = Script::default()
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [
                    release_page(&[("A", 1)]),
                    release_page(&[("A", 1), ("B", 2)]),
                ],
            );
        let rig = rig_in(&root, script, fast_timing(Duration::from_secs(300))).await;
        set_focused(&rig.app, true);
        let mut rx = rig.app.store().bus().subscribe();
        rig.sign_in().await;

        let event = wait_event(&mut rx, RELEASES_EVENT).await;
        assert_eq!(event["urns"], json!([urn(2)]));
        let seen_file = rig.dir.path().join("state").join("releases_seen.json");
        settle("seen written", || {
            std::fs::read_to_string(&seen_file).is_ok_and(|text| text.contains("tracks:2"))
        })
        .await;
        assert!(rig.notifier.shown().is_empty());
    });
}

#[test]
fn click_emits_releases_open_and_suppresses_focus_notice() {
    run_in_temp(|root| async move {
        let third = Gate::closed();
        let script = Script::default()
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [
                    release_page(&[("A", 1)]),
                    release_page(&[("A", 1), ("B", 2)]),
                    release_page(&[("A", 1), ("B", 2), ("C", 3)]).until(&third),
                ],
            );
        let rig = rig_in(&root, script, fast_timing(Duration::from_secs(300))).await;
        let mut rx = rig.app.store().bus().subscribe();
        rig.sign_in().await;

        let first = rig.notifier.wait("first alert", 1).await;
        assert_eq!(first[0].id, "releases:1");

        rig.notifier.clicked("chat:99");
        rig.notifier.clicked(&first[0].id);
        let open = wait_event(&mut rx, RELEASES_OPEN_EVENT).await;
        assert_eq!(open, Value::Null);

        set_focused(&rig.app, true);
        wait_window_focused(&mut rx, true).await;
        set_focused(&rig.app, false);
        wait_window_focused(&mut rx, false).await;

        third.open();
        let second = rig.notifier.wait("second alert", 2).await;
        assert_eq!(second[1].id, "releases:2");
        assert!(second[1].body.contains("C"));

        rig.notifier.clicked("chat:100");
        set_focused(&rig.app, true);
        let notice = wait_event(&mut rx, "library.notice").await;
        assert_eq!(notice["kind"], "releases_ready");
        assert_eq!(notice["body"], second[1].body);
    });
}

#[test]
fn expired_window_and_disable_clear_pending_toast() {
    run_in_temp(|root| async move {
        let script = Script::default()
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [
                    release_page(&[("A", 1)]),
                    release_page(&[("A", 1), ("B", 2)]),
                ],
            );
        let rig = rig_in(&root, script, fast_timing(Duration::from_millis(80))).await;
        let mut rx = rig.app.store().bus().subscribe();
        rig.sign_in().await;

        rig.notifier.wait("expired alert", 1).await;
        let armed = Instant::now();
        tokio::time::sleep(Duration::from_millis(160)).await;
        assert!(armed.elapsed() > Duration::from_millis(80));
        set_focused(&rig.app, true);
        wait_window_focused(&mut rx, true).await;

        rig.call("settings.patch", json!({ "release_notifications": false }))
            .await;
        let seen_file = rig.dir.path().join("state").join("releases_seen.json");
        settle("seen cleared", || {
            std::fs::read_to_string(&seen_file).is_ok_and(|text| !text.contains("tracks:1"))
        })
        .await;
        assert!(common::notices(&mut rx).is_empty());
    });
}

#[test]
fn sign_out_and_disable_suppress_stale_toast_before_focus() {
    run_in_temp(|root| async move {
        let third = Gate::closed();
        let script = Script::default()
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [
                    release_page(&[("A", 1)]),
                    release_page(&[("A", 1), ("B", 2)]),
                    release_page(&[("A", 1), ("B", 2), ("C", 3)]).until(&third),
                ],
            );
        let rig = rig_in(&root, script, fast_timing(Duration::from_secs(300))).await;
        rig.call("settings.patch", json!({ "language": "ru" }))
            .await;
        let mut rx = rig.app.store().bus().subscribe();
        rig.sign_in().await;

        let first = rig.notifier.wait("ru alert", 1).await;
        assert_eq!(first[0].title.as_deref(), Some("Новые релизы"));
        assert_eq!(first[0].body, "1 новый релиз: B");

        rig.auth.logout().await;
        let seen_file = rig.dir.path().join("state").join("releases_seen.json");
        settle("seen cleared on sign out", || {
            std::fs::read_to_string(&seen_file).is_ok_and(|text| !text.contains("tracks:1"))
        })
        .await;

        set_focused(&rig.app, true);
        wait_window_focused(&mut rx, true).await;
        assert!(common::notices(&mut rx).is_empty());
    });
}

#[test]
fn restored_session_starts_release_watcher_on_boot() {
    run_in_temp(|root| async move {
        let state_dir = root.join("state");
        std::fs::create_dir_all(&state_dir).unwrap();
        std::fs::write(
            state_dir.join("auth.json"),
            json!({ "version": 1, "value": { "token": "saved-token", "premium": true } })
                .to_string(),
        )
        .unwrap();
        std::fs::write(
            state_dir.join("releases_seen.json"),
            json!({ "version": 1, "value": { "owner": ME, "urns": [urn(1)] } }).to_string(),
        )
        .unwrap();

        let script = Script::default()
            .on("/me", [ok(ME_JSON)])
            .on("/me/subscription", [ok(r#"{"premium":true}"#)])
            .on(
                "/me/followings/tracks",
                [release_page(&[("A", 1), ("Restored Artist", 2)])],
            );
        let server = script.serve().await;
        let status = Server::closed().await;
        let net = net(&root);
        let api = Api::new(net.clone(), endpoints(&server.base, &server.base, &status));
        let store = Store::new(state_dir, tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(20));
        let mut builder = app_builder_with(&root, Arc::new(ScriptedPicker::default()));
        let settings = sc_settings::register(&mut builder, &store, None).unwrap();
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        settle("restored auth user loaded before library register", || {
            auth.session().user.is_some() && auth.session().premium
        })
        .await;

        let player =
            sc_player::register(&mut builder, &store, &api, sc_player::Timing::default()).unwrap();
        let (_prefs_tx, prefs_rx) = watch::channel(Prefs::default());
        let bases = Bases {
            api: server.base.clone(),
            api_star: server.base.clone(),
            stream: server.base.clone(),
            stream_star: server.base.clone(),
            storage: server.base.clone(),
            storage_star: server.base.clone(),
        };
        let cache = sc_cache::register(
            &mut builder,
            sc_cache::Deps {
                net,
                api: api.clone(),
                auth: auth.clone(),
                store: store.clone(),
                bases,
                roots: None,
                transcoder: None,
                decryptor: None,
                prefs: prefs_rx,
                playing: player.playing(),
            },
        )
        .unwrap();
        let notifier = Arc::new(TestNotifier::default());
        let _library = sc_library::register(
            &mut builder,
            Deps {
                store,
                api,
                auth,
                player,
                settings,
                cache,
                timing: fast_timing(Duration::from_secs(300)),
                notifier: Some(notifier.clone()),
            },
        )
        .unwrap();
        let _app = builder.build();

        let alerts = notifier.wait("restored session alert", 1).await;
        assert_eq!(alerts[0].id, "releases:1");
        assert_eq!(alerts[0].body, "1 new release: Restored Artist");
    });
}
