#![allow(dead_code)]

pub mod fixtures;
pub mod star;
pub mod star_data;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};
use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, endpoints, net};
use sc_app::{App, Config, NoPicker, Opener, PortError, Ports, Scope, Slice, Window};
use sc_auth::Auth;
use sc_pay::testing::{FakePayWindow, FakeWindowAction, HeldClock};
use sc_pay::{Pay, PayConfig, register_with_clock};
use sc_pay_card::{Bundle, CONTRACT, Fetch, Flow, Request, Response, SERIAL_FLOOR};
use sc_rpc::ServerMsg;
use sc_store::Store;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tempfile::TempDir;

pub const START_SECS: i64 = 1_800_000_000;
pub const START_MS: u64 = (START_SECS as u64) * 1_000;
pub const KEY_SEED: [u8; 32] = [7u8; 32];

pub fn route(hit: &Hit) -> &str {
    hit.path.split('?').next().unwrap_or("")
}

pub fn signing_key() -> SigningKey {
    SigningKey::from_bytes(&KEY_SEED)
}

pub fn bundle_keys_csv() -> String {
    let vk = signing_key().verifying_key();
    format!("k1:{}", STANDARD.encode(vk.as_bytes()))
}

pub fn sign_bundle(
    entry: &str,
    flow: Flow,
    allowed_hosts: &[&str],
    page_hosts: &[&str],
    script: &str,
) -> Bundle {
    let mut bundle = Bundle {
        contract: CONTRACT,
        serial: SERIAL_FLOOR + 100,
        not_after: START_SECS + 86_400,
        kid: "k1".to_string(),
        entry: entry.to_string(),
        flow,
        allowed_hosts: allowed_hosts.iter().map(|s| (*s).to_string()).collect(),
        page_hosts: page_hosts.iter().map(|s| (*s).to_string()).collect(),
        script: script.to_string(),
        sig: String::new(),
    };
    let sig = signing_key().sign(&bundle.signing_input());
    bundle.sig = STANDARD.encode(sig.to_bytes());
    bundle
}

pub struct RecordingOpener {
    urls: Mutex<Vec<String>>,
}

impl RecordingOpener {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            urls: Mutex::new(Vec::new()),
        })
    }

    pub fn urls(&self) -> Vec<String> {
        self.urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Opener for RecordingOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.urls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(url.to_string());
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

pub struct NoWindow;

impl Window for NoWindow {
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
    fn set_fullscreen(&self, _fullscreen: bool) -> Result<(), PortError> {
        Ok(())
    }
    fn is_fullscreen(&self) -> Result<bool, PortError> {
        Ok(false)
    }
}

type FetchFn = dyn Fn(&Request) -> Response + Send + Sync;

pub struct ScriptedFetch {
    seen: Mutex<Vec<String>>,
    bodies: Mutex<Vec<String>>,
    handler: Arc<FetchFn>,
}

impl ScriptedFetch {
    pub fn new(handler: impl Fn(&Request) -> Response + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            seen: Mutex::new(Vec::new()),
            bodies: Mutex::new(Vec::new()),
            handler: Arc::new(handler),
        })
    }

    pub fn bodies(&self) -> Vec<String> {
        self.bodies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn urls(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Fetch for ScriptedFetch {
    fn call(&self, request: Request) -> Response {
        self.bodies
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(String::from_utf8_lossy(&request.body).into_owned());
        self.seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(request.url.clone());
        (self.handler)(&request)
    }
}

pub struct Rig {
    pub dir: TempDir,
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
        self.app
            .dispatch("auth.set_session", json!({ "token": "sess-1" }))
            .await
            .unwrap();
        self.wait_slice::<Value>("auth.session", |v| v["loggedIn"] == true)
            .await;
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
