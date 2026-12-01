#![allow(dead_code)]

mod clock;
mod convs;
mod http;
mod origin;
mod ports;
mod vault;

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Reply, Server as ApiServer, endpoints, net};
use sc_app::{App, Config, NoPicker, Ports};
use sc_auth::Auth;
use sc_chat::api::wire::RegisterDevice;
use sc_chat::store::SyncState;
use sc_chat::testkit::fixtures::{answer, device};
use sc_chat::testkit::{DEVICE, ME, START_MS, Server, Step, TestClock};
use sc_chat::{ConvId, ConversationMeta, ConversationSummary, Tier, UserRef};
use sc_chat_app::{Chat, Deps, Origins, register};
use sc_store::Store;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::runtime::Handle;
use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

pub use clock::HeldClock;
pub use convs::{chat, direct, group, id, request, user, view_of};
pub use http::{Answer, serve};
pub use origin::Origin;
pub use ports::{Badges, Opened};
pub use vault::TestVault;

pub const TOKEN: &str = "session-token";
pub const INC: Uuid = Uuid::from_u128(0x1c);
pub const GONE: Uuid = Uuid::from_u128(0x60e);
const USER: &str = r#"{"id":100,"urn":"soundcloud:users:100","username":"loli"}"#;

#[derive(Default)]
pub struct Seed {
    pub convs: Vec<ConversationSummary>,
    pub users: Vec<UserRef>,
    pub metas: Vec<(ConvId, ConversationMeta)>,
    pub requests: u32,
}

pub struct Rig {
    pub app: App,
    pub auth: Auth,
    pub server: Arc<Server>,
    pub origin: Origin,
    pub clock: Arc<HeldClock>,
    pub vault: Arc<TestVault>,
    pub badge: Arc<Badges>,
    pub opened: Arc<Opened>,
    pub synced: Arc<watch::Sender<bool>>,
    _api: ApiServer,
    _root: tempfile::TempDir,
}

impl Rig {
    pub async fn start() -> Self {
        Self::with(TestVault::default()).await
    }

    pub async fn with(vault: TestVault) -> Self {
        let root = tempfile::tempdir().unwrap();
        let server = Arc::new(Server::new(
            &[Tier::Direct],
            Arc::new(TestClock::at(START_MS)),
        ));
        let origin = Origin::start(server.clone()).await;
        let api_server = ApiServer::start(|hit| match hit.path.starts_with("/me") {
            true => Reply::json(200, USER),
            false => Reply::json(200, "{}"),
        })
        .await;
        let closed = ApiServer::closed().await;
        let net = net(root.path());
        let api = Api::new(
            net.clone(),
            endpoints(&api_server.base, &api_server.base, &closed),
        );
        let store = Store::new(root.path().join("state"), Handle::current());
        let opened = Arc::new(Opened::default());
        let config = Config {
            version: "0.1.0".into(),
            data_dir: root.path().join("data"),
            cache_dir: root.path().join("cache"),
        };
        let ports = Ports {
            window: Arc::new(ports::NoWindow),
            opener: opened.clone(),
            picker: Arc::new(NoPicker),
        };
        let mut builder = App::builder(config, Handle::current(), ports);
        let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
        let clock = Arc::new(HeldClock::at(START_MS));
        let vault = Arc::new(vault);
        let badge = Arc::new(Badges::default());
        let deps = Deps {
            dir: root.path().join("chat"),
            device: RegisterDevice {
                platform: "macos".into(),
                name: "macOS".into(),
                app_version: "1.0.0".into(),
                caps: Vec::new(),
            },
            vault: vault.clone(),
            clock: clock.clone(),
            origins: Origins::fixed(&origin.base),
            ock: Some(origin.pin()),
            wake: false,
            public_watch: false,
            net,
            auth: auth.clone(),
            badge: badge.clone(),
        };
        let app = builder.module(register(deps)).build();
        Self {
            app,
            auth,
            server,
            origin,
            clock,
            vault,
            badge,
            opened,
            synced: Arc::new(watch::Sender::new(false)),
            _api: api_server,
            _root: root,
        }
    }

    pub async fn ready() -> Self {
        let rig = Self::start().await;
        rig.script_ready();
        rig.sign_in().await;
        rig.phase("ready").await;
        rig
    }

    pub async fn seeded(seed: Seed) -> Self {
        let rig = Self::start().await;
        rig.seed(seed);
        rig.sign_in().await;
        rig.phase("ready").await;
        rig.synced().await;
        rig
    }

    pub fn chat(&self) -> &Chat {
        self.app.state::<Chat>()
    }

    pub fn script_ready(&self) {
        self.server.json("GET", "/chat/config", config(true));
        self.server.json("POST", "/chat/devices", device_view());
        self.server.json("PUT", "/chat/devices/me", device_view());
    }

    pub async fn sign_in(&self) {
        self.auth.set_session(TOKEN).await.unwrap();
    }

    pub fn seed(&self, seed: Seed) {
        let requests = seed.requests;
        let app = self.app.clone();
        let hook = move || {
            let core = app
                .state::<Chat>()
                .runtime()
                .core()
                .expect("the chat core is open");
            core.store
                .set_sync_state(SyncState {
                    pos: 0,
                    inc: Some(INC),
                })
                .unwrap();
            core.store.put_users(&seed.users).unwrap();
            core.store.put_conversations(&seed.convs).unwrap();
            for (id, meta) in &seed.metas {
                core.store.put_group_meta(*id, meta).unwrap();
            }
            core.sync.load_tally().unwrap();
        };
        self.server.json("GET", "/chat/config", config(true));
        self.server.on(
            "POST",
            "/chat/devices",
            Step::Run(Box::new(hook), Box::new(Step::Json(200, device_view()))),
        );
        self.server.json("PUT", "/chat/devices/me", device_view());
        let mut answered = answer(1, INC, Vec::new());
        answered["gone"] = json!([GONE]);
        answered["requests_count"] = json!(requests);
        self.server.json("POST", "/chat/sync", answered);
        for _ in 0..4 {
            let synced = self.synced.clone();
            let landed = move || {
                synced.send_replace(true);
            };
            self.server
                .on("POST", "/chat/sync", Step::Stall(Box::new(landed)));
        }
    }

    pub async fn synced(&self) {
        let mut synced = self.synced.subscribe();
        tokio::time::timeout(Duration::from_secs(10), synced.wait_for(|landed| *landed))
            .await
            .expect("the first sync lands")
            .unwrap();
    }

    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app
            .dispatch(method, args)
            .await
            .unwrap_or_else(|error| panic!("{method} failed: {error:?}"))
    }

    pub fn slice<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.app
            .store()
            .get(key)
            .map(|found| serde_json::from_value((*found.value).clone()).unwrap())
    }

    pub fn version(&self, key: &str) -> Option<u64> {
        self.app.store().get(key).map(|found| found.version)
    }

    pub async fn until<T: DeserializeOwned + Debug>(
        &self,
        key: &str,
        what: &str,
        done: impl Fn(&T) -> bool,
    ) -> T {
        until(&self.app, key, what, Duration::from_secs(10), done).await
    }

    pub async fn status(&self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        self.until("chat.status", what, done).await
    }

    pub async fn phase(&self, phase: &str) -> Value {
        self.status(&format!("phase {phase}"), |status| status["phase"] == phase)
            .await
    }

    pub async fn listed(&self, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        self.until("chat.list", what, done).await
    }

    pub fn conv(&self, id: ConvId) -> Option<Value> {
        self.slice(&format!("chat_conv:{id}"))
    }
}

pub async fn until<T: DeserializeOwned + Debug>(
    app: &App,
    key: &str,
    what: &str,
    limit: Duration,
    done: impl Fn(&T) -> bool,
) -> T {
    let read = || {
        app.store()
            .get(key)
            .map(|found| serde_json::from_value::<T>((*found.value).clone()).unwrap())
    };
    let mut changes = app.store().bus().subscribe();
    let deadline = Instant::now() + limit;
    loop {
        let now = read();
        if let Some(value) = now.as_ref()
            && done(value)
        {
            return now.unwrap();
        }
        if tokio::time::timeout_at(deadline, changes.recv())
            .await
            .is_err()
        {
            panic!("{what}: {key} is {now:?}");
        }
    }
}

pub fn ids(list: &Value) -> Vec<ConvId> {
    serde_json::from_value(list["ids"].clone()).unwrap()
}

pub fn config(enabled: bool) -> Value {
    json!({
        "enabled": enabled,
        "access": "all",
        "send_paused": false,
        "hold_max_ms": 20_000,
        "server_now": START_MS,
        "incarnation": "00000000-0000-0000-0000-000000000000",
        "ock_current": 1,
        "limits": {
            "text_max": 4096,
            "embeds_max": 3,
            "group_members_max": 200,
            "devices_max": 10,
            "envelope_max": 65_536,
            "disappearing_ttls": [3_600],
        },
        "user_id": ME,
        "media": {
            "uploads": true,
            "star": true,
            "quota": 1_073_741_824,
            "used": 1_024,
            "limits": {"album_max": 10, "room_album_max": 4},
        },
    })
}

pub fn device_view() -> Value {
    device(DEVICE, START_MS, true, true)
}
