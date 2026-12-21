#![allow(dead_code, unused_imports)]

pub mod fixtures;
pub mod star;
pub mod star_data;
mod stubs;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, endpoints, net};
use sc_app::{App, Config, NoPicker, Ports, Scope, Slice};
use sc_auth::Auth;
use sc_pay::testing::{FakePayWindow, FakeWindowAction, HeldClock};
use sc_pay::{Pay, PayConfig, register_with_clock};
use sc_pay_card::Fetch;
use sc_rpc::ServerMsg;
use sc_store::Store;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

pub use stubs::{
    NoWindow, RecordingOpener, ScriptedFetch, bundle_keys_csv, sign_bundle, sign_bundle_v3,
    signing_key,
};

pub const START_SECS: i64 = 1_800_000_000;
pub const START_MS: u64 = (START_SECS as u64) * 1_000;
pub const KEY_SEED: [u8; 32] = [7u8; 32];

pub fn route(hit: &Hit) -> &str {
    hit.path.split('?').next().unwrap_or("")
}

pub struct Rig {
    pub app: App,
    pub auth: Auth,
    pub pay: Pay,
    pub clock: Arc<HeldClock>,
    pub window: Arc<FakePayWindow>,
    pub opener: Arc<RecordingOpener>,
    pub pay_server: Server,
    pub catalog_server: Server,
    pub catalog_premium: Arc<AtomicBool>,
    pub settings: Slice<star::FakeSettings>,
    pub dir: TempDir,
}

impl Rig {
    pub async fn start(
        pay_handler: impl Fn(&Hit) -> Reply + Send + Sync + 'static,
        window_actions: Vec<FakeWindowAction>,
        card_fetch: Option<Arc<dyn Fetch>>,
    ) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let catalog_premium = Arc::new(AtomicBool::new(false));
        let prem = catalog_premium.clone();
        let catalog_server = Server::start(move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/me" => Reply::json(
                    200,
                    r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#,
                ),
                "/me/subscription" => {
                    let p = prem.load(Ordering::SeqCst);
                    Reply::json(200, &json!({ "premium": p }).to_string())
                }
                _ => Reply::json(200, "{}"),
            }
        })
        .await;
        let pay_server = Server::start(pay_handler).await;
        let closed = Server::closed().await;
        let net = net(dir.path());
        let api = Api::new(
            net.clone(),
            endpoints(&catalog_server.base, &catalog_server.base, &closed),
        );
        let store = Store::new(dir.path().join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(5));
        let opener = RecordingOpener::new();
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: opener.clone(),
            picker: Arc::new(NoPicker),
        };
        let config = Config {
            version: "9.1.0".into(),
            data_dir: dir.path().join("data"),
            cache_dir: dir.path().join("cache"),
        };
        let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
        let settings = builder.slice(
            "settings.core",
            star::FakeSettings {
                language: "en".to_string(),
            },
        );
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let clock = HeldClock::at(START_MS);
        let window = FakePayWindow::new(window_actions);
        let pay_config = PayConfig {
            base: pay_server.base.clone(),
            device_id: Some("dev-test-1".to_string()),
            bundle_keys: bundle_keys_csv(),
            pay_window: Some(window.clone()),
            card_fetch,
            ..PayConfig::default()
        };
        let pay = register_with_clock(&mut builder, &net, &auth, &api, pay_config, clock.clone());
        let app = builder.build();
        Self {
            dir,
            app,
            auth,
            pay,
            clock,
            window,
            opener,
            pay_server,
            catalog_server,
            catalog_premium,
            settings,
        }
    }

    pub async fn sign_in(&self) {
        let mut resets = self.pay.subscribe_account_resets();
        let before = *resets.borrow_and_update();
        self.app
            .dispatch("auth.set_session", json!({ "token": "sess-1" }))
            .await
            .unwrap();
        self.wait_slice::<Value>("auth.session", |v| v["logged_in"] == true)
            .await;
        tokio::time::timeout(
            Duration::from_secs(5),
            resets.wait_for(|&count| count > before),
        )
        .await
        .expect("timed out waiting for pay account reset after sign_in")
        .unwrap();
    }

    pub async fn wait_auth_premium(&self, want: bool) {
        self.wait_slice::<Value>("auth.session", |v| v["premium"] == want)
            .await;
    }

    pub async fn call(&self, method: &str, args: Value) {
        self.app.dispatch(method, args).await.unwrap();
    }

    pub fn slice<T: DeserializeOwned>(&self, key: &str) -> T {
        let snap = self.app.snapshot(&[key.to_string()]);
        let raw = &snap.slices[0].value;
        serde_json::from_value((**raw).clone()).unwrap()
    }

    pub fn version(&self, key: &str) -> u64 {
        self.app.snapshot(&[key.to_string()]).slices[0].version
    }

    pub async fn wait_slice<T: DeserializeOwned>(
        &self,
        key: &str,
        check: impl Fn(&T) -> bool,
    ) -> T {
        let mut feed = self.app.feed(Scope::Main);
        feed.subscribe(vec![key.to_string()]);
        let current: T = self.slice(key);
        if check(&current) {
            return current;
        }
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                match feed.next().await {
                    Some(ServerMsg::Slice(msg)) if msg.key.as_ref() == key => {
                        let val: T = serde_json::from_value((*msg.value).clone()).unwrap();
                        if check(&val) {
                            return val;
                        }
                    }
                    Some(_) => {}
                    None => panic!("feed closed while waiting on {key}"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting on {key}"))
    }
}
