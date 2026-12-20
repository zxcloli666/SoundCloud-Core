#![allow(dead_code, unused_imports)]

mod fixtures;
mod wait;

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder_with, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Change};
use sc_auth::Auth;
use sc_cache::{Bases, Prefs};
use sc_library::{Deps, Library};
use sc_lyrics::{Lyrics, Parts, Timing};
use sc_player::Player;
use sc_settings::SettingsHandle;
use sc_store::Store;
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;
use tokio::sync::watch;

pub use fixtures::*;
pub use wait::{notices, writes};

const HANG: Duration = Duration::from_secs(600);

pub struct Rig {
    pub app: App,
    pub lyrics: Lyrics,
    pub player: Player,
    pub auth: Auth,
    pub settings: SettingsHandle,
    pub library: Library,
    pub server: Server,
    pub script: Script,
    pub root: std::path::PathBuf,
    _prefs: watch::Sender<Prefs>,
}

pub fn timing() -> Timing {
    Timing {
        retry: Duration::from_millis(5),
        poll_fast: Duration::from_millis(10),
        poll_fast_window: Duration::from_secs(60),
        poll_slow: Duration::from_millis(10),
        poll_limit: Duration::from_secs(120),
        background: Duration::from_millis(10),
        own_retry: Duration::from_millis(10),
        find_debounce: Duration::from_millis(10),
        find_fresh: Duration::from_secs(300),
        align_poll: Duration::from_millis(10),
        align_poll_limit: 25,
    }
}

pub async fn rig(script: Script) -> (TempDir, Rig) {
    let dir = tempfile::tempdir().unwrap();
    let rig = open(dir.path(), script, timing()).await;
    (dir, rig)
}

pub async fn open(root: &Path, script: Script, timing: Timing) -> Rig {
    let script = script
        .on("/me", [ok(ME_JSON)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)]);
    let server = {
        let script = script.clone();
        Server::start(move |hit| script.answer(hit)).await
    };
    let files = Server::start(|_| Reply::json(200, "{}").after(HANG)).await;
    let status = Server::closed().await;
    let net = net(root);
    let api = Api::new(net.clone(), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder_with(root, Arc::new(ScriptedPicker::default()));
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, player_timing()).unwrap();
    let (prefs, prefs_rx) = watch::channel(Prefs::default());
    let cache = sc_cache::register(
        &mut builder,
        sc_cache::Deps {
            net,
            api: api.clone(),
            auth: auth.clone(),
            store: store.clone(),
            bases: bases(&files.base),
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
            store: store.clone(),
            api: api.clone(),
            auth: auth.clone(),
            player: player.clone(),
            settings: settings.clone(),
            cache,
            timing: library_timing(),
            notifier: None,
        },
    )
    .unwrap();
    let lyrics = sc_lyrics::register(
        &mut builder,
        &store,
        Parts {
            api,
            auth: auth.clone(),
            player: player.clone(),
            settings: settings.clone(),
            library: library.clone(),
            timing,
        },
    )
    .unwrap();
    Rig {
        app: builder.build(),
        lyrics,
        player,
        auth,
        settings,
        library,
        server,
        script,
        root: root.to_path_buf(),
        _prefs: prefs,
    }
}

fn bases(files: &str) -> Bases {
    Bases {
        api: files.to_string(),
        api_star: files.to_string(),
        stream: files.to_string(),
        stream_star: files.to_string(),
        storage: files.to_string(),
        storage_star: files.to_string(),
    }
}

fn player_timing() -> sc_player::Timing {
    sc_player::Timing {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: HANG,
        resync: Duration::from_secs(1),
        taste_wait: HANG,
    }
}

fn library_timing() -> sc_library::Timing {
    sc_library::Timing {
        sweep: HANG,
        recheck: HANG,
        sync_poll: HANG,
        ..sc_library::Timing::default()
    }
}

impl Rig {
    pub async fn sign_in(&self) {
        self.auth.set_session("t").await.unwrap();
        self.until("the user is known", || self.auth.session().user.is_some())
            .await;
    }

    pub fn play(&self, id: i64) {
        self.player.play(track(id), Some(vec![track(id)]), None);
        self.player.set_clock(0.0, false);
    }

    pub fn at(&self, secs: f64, running: bool) {
        self.player.set_clock(secs, running);
    }

    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app.dispatch(method, args).await.unwrap()
    }

    pub async fn fail(&self, method: &str, args: Value) -> String {
        self.app.dispatch(method, args).await.unwrap_err().code
    }

    pub fn get(&self, key: &str) -> Option<Value> {
        self.app
            .store()
            .get(key)
            .map(|slice| Value::clone(&slice.value))
    }

    pub fn entry(&self, id: i64) -> Value {
        self.get(&format!("lyrics:{}", urn(id)))
            .unwrap_or(Value::Null)
    }

    pub fn edit(&self, id: i64) -> String {
        self.lyrics.edit_text(&urn(id))
    }

    pub fn active(&self) -> Value {
        self.get("lyrics.active").unwrap()
    }

    pub fn keys(&self, prefix: &str) -> Vec<String> {
        self.app
            .snapshot(&[prefix.to_string()])
            .slices
            .iter()
            .map(|slice| slice.key.to_string())
            .collect()
    }

    pub fn changes(&self) -> Receiver<Change> {
        self.app.store().bus().subscribe()
    }
}
