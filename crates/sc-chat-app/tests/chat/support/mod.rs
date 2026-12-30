#![allow(dead_code)]

mod bucket;
mod build;
mod clock;
mod convs;
mod fakes;
mod feed;
mod full_app;
mod http;
mod origin;
mod ports;
mod steps;
mod vault;
mod views;

use std::fmt::Debug;
use std::sync::Arc;
use std::time::Duration;

use sc_api::testing::Server as ApiServer;
use sc_app::App;
use sc_auth::Auth;
use sc_chat::testkit::Server;
use sc_chat::{ConvId, ConversationMeta, ConversationSummary, UserRef};
use sc_chat_app::Chat;
use sc_library::Library;
use sc_link::testing::HeldClock as LinkClock;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::time::Instant;
use uuid::Uuid;

pub use bucket::{Bucket, QUOTA, committed, noisy, png};
pub use clock::HeldClock;
pub use convs::{chat, direct, group, id, request, user, view_of};
pub use fakes::{Alerts, Picks};
pub use feed::{client, edit_from, entry_of, post_from, post_with, posts, said};
pub use full_app::full_app;
pub use http::{Answer, serve};
pub use origin::Origin;
pub use ports::{Badges, Opened};
pub use steps::{config, delayed, device_view};
pub use vault::TestVault;
pub use views::{peer_seed, rows, seqs, text};

use steps::ready_steps;

pub const TOKEN: &str = "session-token";
pub const INC: Uuid = Uuid::from_u128(0x1c);
pub const GONE: Uuid = Uuid::from_u128(0x60e);
pub const WAIT: Duration = Duration::from_secs(30);
pub use build::TRACK_URN;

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
    pub link_clock: LinkClock,
    pub vault: Arc<TestVault>,
    pub badge: Arc<Badges>,
    pub opened: Arc<Opened>,
    pub alerts: Arc<Alerts>,
    pub picks: Arc<Picks>,
    pub library: Option<Library>,
    api: ApiServer,
    closed: String,
    stop: build::Stop,
    root: tempfile::TempDir,
}

impl Rig {
    pub async fn start() -> Self {
        Self::with(TestVault::default()).await
    }

    pub async fn with(vault: TestVault) -> Self {
        Self::build(vault, false).await
    }

    pub async fn build(vault: TestVault, public_watch: bool) -> Self {
        build::assemble(build::Shared::new(vault).await, public_watch, false)
    }

    pub async fn with_library() -> Self {
        build::assemble(build::Shared::new(TestVault::default()).await, false, true)
    }

    pub async fn primed(prime: impl FnOnce(&std::path::Path)) -> Self {
        let shared = build::Shared::new(TestVault::default()).await;
        prime(shared.root.path());
        build::assemble(shared, false, false)
    }

    pub async fn restart(self) -> Self {
        self.restart_with(|_| {}).await
    }

    pub async fn reopened(self) -> Self {
        let rig = self.restart_with(ready_steps).await;
        rig.sign_in().await;
        rig.phase("ready").await;
        rig
    }

    async fn restart_with(self, before: impl FnOnce(&Server)) -> Self {
        let Rig {
            app,
            server,
            origin,
            clock,
            vault,
            badge,
            opened,
            alerts,
            picks,
            library,
            api,
            closed,
            mut stop,
            root,
            ..
        } = self;
        stop.status = None;
        let mut status = app.state::<Chat>().runtime().status();
        drop(app);
        drop(stop);
        let stopped = async { while status.changed().await.is_ok() {} };
        tokio::time::timeout(WAIT, stopped)
            .await
            .expect("the old chat runtime stops");
        before(&server);
        let shared = build::Shared {
            root,
            server,
            origin,
            api,
            closed,
            vault,
            clock,
            badge,
            opened,
            alerts,
            picks,
        };
        build::assemble(shared, false, library.is_some())
    }

    pub fn root(&self) -> &std::path::Path {
        self.root.path()
    }

    pub async fn ready() -> Self {
        let rig = Self::start().await;
        rig.script_ready();
        rig.sign_in().await;
        rig.phase("ready").await;
        rig
    }

    pub async fn seeded(seed: Seed) -> Self {
        Self::seeded_on(seed, false).await
    }

    pub async fn seeded_on(seed: Seed, public_watch: bool) -> Self {
        let rig = Self::prepared(seed, public_watch).await;
        rig.go().await;
        rig
    }

    pub async fn prepared(seed: Seed, public_watch: bool) -> Self {
        let rig = Self::build(TestVault::default(), public_watch).await;
        rig.seed(seed);
        rig
    }

    pub async fn go(&self) {
        self.sign_in().await;
        self.phase("ready").await;
        self.synced().await;
    }

    pub fn chat(&self) -> &Chat {
        self.app.state::<Chat>()
    }

    pub fn script_ready(&self) {
        ready_steps(&self.server);
    }

    pub async fn sign_in(&self) {
        self.auth.set_session(TOKEN).await.unwrap();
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
        until(&self.app, key, what, WAIT, done).await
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
