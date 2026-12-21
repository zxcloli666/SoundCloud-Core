use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, endpoints, net};
use sc_app::{App, Config, Event, NoPicker, Ports, Scope, Slice};
use sc_auth::Auth;
use sc_notify::{Alert, ClickHandler, Notifier};
use sc_pay::testing::HeldClock;
use sc_pay::{Pay, PayConfig, register_with_clock};
use sc_rpc::ServerMsg;
use sc_store::Store;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use ts_rs::TS;

use super::{NoWindow, RecordingOpener, START_MS};

pub const DEC_15: i64 = 1_797_321_600;
pub const DAY: i64 = 86_400;

#[derive(Default)]
pub struct Alerts(Mutex<Vec<Alert>>);

impl Alerts {
    pub fn all(&self) -> Vec<Alert> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for Alerts {
    fn show(&self, alert: Alert) {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(alert);
    }
    fn on_click(&self, _handler: ClickHandler) {}
    fn clicked(&self, _id: &str) {}
}

#[derive(Clone, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub struct FakeNow {
    pub track: Option<String>,
    pub playing: bool,
}

#[derive(Clone, Serialize, TS)]
pub struct FakeSettings {
    pub language: String,
}

#[derive(Clone, Serialize, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum FakeNotice {
    SuperlikeLimit { urn: String },
}

pub struct StarRig {
    pub app: App,
    pub auth: Auth,
    pub pay: Pay,
    pub clock: Arc<HeldClock>,
    pub opener: Arc<RecordingOpener>,
    pub alerts: Arc<Alerts>,
    pub pay_server: Server,
    pub catalog_server: Server,
    pub premium: Arc<AtomicBool>,
    pub now: Slice<FakeNow>,
    pub settings: Slice<FakeSettings>,
    pub notice: Event<FakeNotice>,
}

impl StarRig {
    pub async fn start(
        dir: &Path,
        start_secs: i64,
        pay: impl Fn(&Hit) -> Reply + Send + Sync + 'static,
        catalog: impl Fn(&Hit) -> Reply + Send + Sync + 'static,
    ) -> Self {
        let premium = Arc::new(AtomicBool::new(false));
        let flag = premium.clone();
        let catalog_server = Server::start(move |hit| {
            let path = hit.path.split('?').next().unwrap_or("");
            match path {
                "/me" => Reply::json(
                    200,
                    r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#,
                ),
                "/me/subscription" => {
                    let p = flag.load(Ordering::SeqCst);
                    Reply::json(200, &json!({ "premium": p }).to_string())
                }
                _ => catalog(hit),
            }
        })
        .await;
        let pay_server = Server::start(pay).await;
        let closed = Server::closed().await;
        let net = net(dir);
        let api = Api::new(
            net.clone(),
            endpoints(&catalog_server.base, &catalog_server.base, &closed),
        );
        let store = Store::new(dir.join("state"), tokio::runtime::Handle::current())
            .with_throttle(Duration::from_millis(5));
        let opener = RecordingOpener::new();
        let ports = Ports {
            window: Arc::new(NoWindow),
            opener: opener.clone(),
            picker: Arc::new(NoPicker),
        };
        let config = Config {
            version: "9.1.0".into(),
            data_dir: dir.join("data"),
            cache_dir: dir.join("cache"),
        };
        let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
        let now = builder.slice(
            "player.now",
            FakeNow {
                track: None,
                playing: false,
            },
        );
        let settings = builder.slice(
            "settings.core",
            FakeSettings {
                language: "en".to_string(),
            },
        );
        let notice = builder.event::<FakeNotice>("library.notice");
        sc_api::register(&mut builder, &store, &api).unwrap();
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let clock = HeldClock::at(start_secs as u64 * 1_000 + (START_MS % 1_000));
        let alerts = Arc::new(Alerts::default());
        let notifier: Arc<dyn Notifier> = alerts.clone();
        let pay_config = PayConfig {
            base: pay_server.base.clone(),
            device_id: Some("dev-test-1".to_string()),
            notifier: Some(notifier),
            ..PayConfig::default()
        };
        let pay = register_with_clock(&mut builder, &net, &auth, &api, pay_config, clock.clone());
        let app = builder.build();
        Self {
            app,
            auth,
            pay,
            clock,
            opener,
            alerts,
            pay_server,
            catalog_server,
            premium,
            now,
            settings,
            notice,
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

    pub async fn call(&self, method: &str, args: Value) {
        self.app.dispatch(method, args).await.unwrap();
    }

    pub fn slice<T: DeserializeOwned>(&self, key: &str) -> T {
        let snap = self.app.snapshot(&[key.to_string()]);
        serde_json::from_value((*snap.slices[0].value).clone()).unwrap()
    }

    pub fn version(&self, key: &str) -> u64 {
        self.app.snapshot(&[key.to_string()]).slices[0].version
    }

    pub fn focus(&self, focused: bool) {
        self.app.window().update(|w| w.focused = focused);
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

    pub async fn settle(&self) {
        for _ in 0..30 {
            tokio::task::yield_now().await;
        }
    }
}

pub async fn wait_count(server: &Server, path: &str, want: usize) {
    tokio::time::timeout(Duration::from_secs(5), async {
        while server.count(path) < want {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "{path} was asked {} times, wanted {want}",
            server.count(path)
        )
    });
}
