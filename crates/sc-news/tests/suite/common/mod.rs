#![allow(dead_code, unused_imports)]

mod fakes;
mod servers;

use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply as ApiReply, Server as ApiServer, endpoints};
use sc_app::testing::ScriptedPicker;
use sc_app::{App, Builder, Change, Config, Ports};
use sc_auth::Auth;
use sc_net::{Net, NetConfig};
use sc_news::{NewsConfig, NewsDeps, NewsHandle};
use sc_settings::SettingsHandle;
use sc_store::Store;
use serde_json::{Value, json};

pub use fakes::{DirectOnly, NoWindow, RecordingOpener, TestClock};
pub use servers::{DirectServer, MirrorServer, closed_base, sha256_hex};

pub const DEADLINE: Duration = Duration::from_secs(30);
pub const NOW_MS: u64 = 1_796_220_000_000;
pub const REV: &str = "1111111111111111111111111111111111111111";
pub const REV_2: &str = "2222222222222222222222222222222222222222";
pub const WEBP_BYTES: &[u8] =
    b"RIFF\x18\x00\x00\x00WEBPVP8L\x0c\x00\x00\x00\x2f\x00\x00\x00\x00\x00\x00\x00";
pub const PNG_BYTES: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D,
];

pub struct Rig {
    pub app: App,
    pub news: NewsHandle,
    pub settings: SettingsHandle,
    pub auth: Auth,
    pub opener: Arc<RecordingOpener>,
    pub premium_flag: Arc<Mutex<bool>>,
    _api_server: ApiServer,
}

impl Rig {
    pub async fn start(
        root: &Path,
        version: &str,
        raw_base: &str,
        mirror_base: &str,
        config_fn: impl FnOnce(&mut NewsConfig),
        extra_modules: impl FnOnce(&mut Builder),
    ) -> Self {
        let premium_flag = Arc::new(Mutex::new(false));
        let flag = Arc::clone(&premium_flag);
        let api_server = ApiServer::start(move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/me" => ApiReply::json(
                    200,
                    r#"{"id":1,"urn":"soundcloud:users:1","username":"tester"}"#,
                ),
                "/me/subscription" => {
                    let premium = *flag.lock().unwrap_or_else(PoisonError::into_inner);
                    ApiReply::json(200, &format!(r#"{{"premium":{premium}}}"#))
                }
                "/auth/logout" => ApiReply::json(200, "{}"),
                _ => ApiReply::json(200, "{}"),
            }
        })
        .await;

        let config = Config {
            version: version.to_owned(),
            data_dir: root.to_path_buf(),
            cache_dir: root.join("cache"),
        };
        let opener = RecordingOpener::new();
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: opener.clone(),
            picker: Arc::new(ScriptedPicker::default()),
        };
        let runtime = tokio::runtime::Handle::current();
        let store = Store::new(root.join("state"), runtime.clone())
            .with_throttle(Duration::from_millis(20));

        let mut net_cfg = NetConfig::new(root.join("net"), root.join("cache"));
        net_cfg.images_upstream = mirror_base.to_owned();
        net_cfg.system_proxy = Some(Arc::new(DirectOnly));
        let net = Net::new(net_cfg).unwrap();
        let api = Api::new(
            net.clone(),
            endpoints(&api_server.base, &api_server.base, &api_server.base),
        );

        let mut builder = App::builder(config, runtime, ports);
        let settings = sc_settings::register(&mut builder, &store, None).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        extra_modules(&mut builder);

        let mut news_cfg = NewsConfig {
            raw_base: raw_base.to_owned(),
            os: "macos".to_owned(),
            startup_delay: Duration::from_secs(3600),
            check_interval: Duration::from_secs(3600),
            check_jitter: Duration::ZERO,
            manual_throttle: Duration::ZERO,
            ..NewsConfig::default()
        };
        config_fn(&mut news_cfg);

        let news = sc_news::register(
            &mut builder,
            NewsDeps {
                store,
                net,
                settings: settings.clone(),
                auth: auth.clone(),
            },
            news_cfg,
        )
        .unwrap();
        let app = builder.build();
        sc_news::bind(&app);
        Self {
            app,
            news,
            settings,
            auth,
            opener,
            premium_flag,
            _api_server: api_server,
        }
    }

    pub async fn flush(&self) {
        self.news.flush().await.unwrap();
        self.settings.flush().await.unwrap();
    }

    pub async fn shutdown(self) {
        self.news.shutdown();
        self.flush().await;
    }
}

pub async fn wait_until(label: &str, mut check: impl FnMut() -> bool) {
    tokio::time::timeout(DEADLINE, async {
        loop {
            if check() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out waiting for {label}"));
}

pub async fn wait_slice(
    rx: &mut tokio::sync::broadcast::Receiver<Change>,
    key: &str,
    check: impl Fn(&Value) -> bool,
) -> Value {
    tokio::time::timeout(DEADLINE, async {
        loop {
            if let Ok(Change::Slice(slice)) = rx.recv().await
                && &*slice.key == key
                && check(&slice.value)
            {
                return Value::clone(&slice.value);
            }
        }
    })
    .await
    .expect("slice did not update within deadline")
}

pub fn rfc3339_utc(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

pub fn make_index(rev: &str, items: Vec<Value>, revoked: Vec<Value>) -> Value {
    json!({
        "schema": 1,
        "generated": "2026-12-02T12:00:00Z",
        "rev": rev,
        "items": items,
        "revoked": revoked,
    })
}

pub fn make_item(
    id: &str,
    kind: &str,
    published_at: &str,
    hash_seed: &str,
    title: &str,
    body: &str,
) -> Value {
    json!({
        "id": id,
        "rev": REV,
        "hash": sha256_hex(hash_seed.as_bytes()),
        "kind": kind,
        "publishedAt": published_at,
        "priority": 0,
        "style": { "accent": "sky", "tone": "info" },
        "text": {
            "en": { "title": title, "body": body }
        },
        "media": [],
        "actions": []
    })
}
