#![allow(dead_code)]

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server, app_builder_with, endpoints, net};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Change};
use sc_audio::{Engine, EngineConfig};
use sc_auth::Auth;
use sc_model::Track;
use sc_player::{Player, Timing};
use sc_settings::SettingsHandle;
use sc_sound_app::{Parts, Sound};
use sc_store::Store;
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::broadcast::Receiver;

const USER: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;

pub struct Rig {
    pub app: App,
    pub sound: Sound,
    pub player: Player,
    pub auth: Auth,
    pub settings: SettingsHandle,
    pub server: Server,
    pub picker: ScriptedPicker,
}

pub async fn rig(premium: bool) -> (TempDir, Rig) {
    let dir = tempfile::tempdir().unwrap();
    let rig = open(dir.path(), premium).await;
    (dir, rig)
}

pub async fn open(root: &Path, premium: bool) -> Rig {
    let server = Server::start(
        move |hit| match hit.path.split('?').next().unwrap_or_default() {
            "/me" => Reply::json(200, USER),
            "/me/subscription" => Reply::json(200, &json!({ "premium": premium }).to_string()),
            _ => Reply::json(200, "{}"),
        },
    )
    .await;
    let status = Server::closed().await;
    let api = Api::new(net(root), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let picker = ScriptedPicker::default();
    let mut builder = app_builder_with(root, Arc::new(picker.clone()));
    let settings = sc_settings::register(&mut builder, &store, None).unwrap();
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let player = sc_player::register(&mut builder, &store, &api, timing()).unwrap();
    let engine = Engine::start(EngineConfig {
        cache_dir: None,
        silent: true,
    });
    let sound = sc_sound_app::register(
        &mut builder,
        &store,
        Parts {
            player: player.clone(),
            settings: settings.clone(),
            engine,
            auth: auth.clone(),
        },
    )
    .unwrap();
    let rig = Rig {
        app: builder.build(),
        sound,
        player,
        auth,
        settings,
        server,
        picker,
    };
    if premium && !rig.auth.premium() {
        rig.auth.set_session("token").await.unwrap();
        settle("premium comes", || rig.auth.premium()).await;
        settle("effects unlock", || {
            rig.slice("sound.effects")["locked"] == false
        })
        .await;
    }
    rig
}

fn timing() -> Timing {
    Timing {
        source_retries: vec![Duration::from_millis(10)],
        top_up_delay: Duration::from_secs(3600),
        resync: Duration::from_secs(1),
        taste_wait: Duration::from_secs(2),
    }
}

pub fn write_old(root: &Path, file: &str, version: u32, state: Value) {
    let dir = root.join("data");
    fs::create_dir_all(&dir).unwrap();
    let body = json!({ "state": state, "version": version });
    fs::write(dir.join(file), body.to_string()).unwrap();
}

pub fn track(id: i64) -> Track {
    serde_json::from_value(json!({
        "id": id,
        "urn": urn(id),
        "title": format!("track {id}"),
        "duration": 180000,
        "user": { "id": 1, "urn": "soundcloud:users:1", "username": "artist" },
    }))
    .unwrap()
}

pub fn urn(id: i64) -> String {
    format!("soundcloud:tracks:{id}")
}

impl Rig {
    pub fn play(&self, ids: &[i64]) {
        let tracks: Vec<Track> = ids.iter().copied().map(track).collect();
        self.player.play(tracks[0].clone(), Some(tracks), None);
    }

    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app.dispatch(method, args).await.unwrap()
    }

    pub async fn fail(&self, method: &str, args: Value) -> String {
        self.app.dispatch(method, args).await.unwrap_err().code
    }

    pub fn slice(&self, key: &str) -> Value {
        Value::clone(&self.app.store().get(key).expect(key).value)
    }

    pub fn rate(&self) -> f64 {
        self.player.now().rate
    }

    pub async fn on_track(&self, id: i64) {
        settle("the track plays", || {
            self.player.now().track == Some(urn(id))
        })
        .await;
        settle("the sound follows the track", || {
            self.slice("player.now")["track"] == urn(id)
        })
        .await;
        quiet(80).await;
    }
}

impl Rig {
    pub async fn heard(&self, rate: f64) {
        settle("the sound hears the rate", || {
            let tokens = self.slice("sound.tokens")["tokens"].clone();
            let shown = tokens
                .as_array()
                .unwrap()
                .iter()
                .find(|token| token["id"] == "rate")
                .map(|token| token["rate"].clone());
            match shown {
                Some(shown) => shown == rate,
                None => rate == 1.0,
            }
        })
        .await;
    }
}

pub fn count(changes: &mut Receiver<Change>, key: &str) -> usize {
    std::iter::from_fn(|| changes.try_recv().ok())
        .filter(|change| matches!(change, Change::Slice(slice) if &*slice.key == key))
        .count()
}

pub async fn settle(what: &str, check: impl Fn() -> bool) {
    for _ in 0..500 {
        if check() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("never settled: {what}");
}

pub async fn quiet(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}
