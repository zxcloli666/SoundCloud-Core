#![allow(dead_code, unused_imports)]

mod fake;

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, endpoints, net};
use sc_app::{App, Change, Config, NoPicker, Opener, PortError, Ports, Window};
use sc_auth::Auth;
use sc_link::testing::HeldClock;
use sc_link::{Link, Sealed};
use sc_store::Store;
use serde_json::Value;
use tokio::sync::broadcast::Receiver;

pub use fake::FakeSealed;

pub const USER: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;
pub const NOW: u64 = 1_800_000_000_000;

#[derive(Clone, Default)]
pub struct Backend(Arc<Mutex<HashMap<String, VecDeque<Reply>>>>);

impl Backend {
    pub fn on(&self, method: &str, path: &str, replies: impl IntoIterator<Item = Reply>) {
        self.0
            .lock()
            .unwrap()
            .insert(format!("{method} {path}"), replies.into_iter().collect());
    }

    async fn serve(&self) -> Server {
        let backend = self.clone();
        Server::start(move |hit| backend.answer(hit)).await
    }

    fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let key = format!("{} {path}", hit.method);
        let mut routes = self.0.lock().unwrap();
        let Some(queue) = routes.get_mut(&key) else {
            return Reply::json(404, r#"{"message":"no route"}"#);
        };
        if queue.len() > 1 {
            return queue.pop_front().unwrap();
        }
        queue
            .front()
            .cloned()
            .unwrap_or_else(|| Reply::json(200, "{}"))
    }
}

pub fn ok(body: &str) -> Reply {
    Reply::json(200, body)
}

pub fn refused(status: u16, body: &str) -> Reply {
    Reply::json(status, body)
}

#[derive(Default)]
pub struct TestOpener {
    pub opened: Mutex<Vec<String>>,
    pub failing: AtomicBool,
}

impl Opener for TestOpener {
    fn open_url(&self, url: &str) -> Result<(), PortError> {
        self.opened.lock().unwrap().push(url.to_owned());
        if self.failing.load(Ordering::SeqCst) {
            return Err(PortError::new("no browser"));
        }
        Ok(())
    }

    fn reveal_path(&self, _path: &Path) -> Result<(), PortError> {
        Ok(())
    }
}

struct NoWindow;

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

pub struct Rig {
    pub app: App,
    pub link: Link,
    pub auth: Auth,
    pub clock: HeldClock,
    pub server: Server,
    pub backend: Backend,
    pub opener: Arc<TestOpener>,
    pub dir: tempfile::TempDir,
}

pub async fn rig() -> Rig {
    rig_with(None, None).await
}

pub async fn rig_with(sealed: Option<Arc<dyn Sealed>>, token: Option<&str>) -> Rig {
    let dir = tempfile::tempdir().unwrap();
    let rig = start(dir, sealed, HeldClock::new(NOW)).await;
    if let Some(token) = token {
        rig.auth.set_session(token).await.unwrap();
    }
    rig
}

pub async fn start(
    dir: tempfile::TempDir,
    sealed: Option<Arc<dyn Sealed>>,
    clock: HeldClock,
) -> Rig {
    let backend = Backend::default();
    backend.on("GET", "/me", [ok(USER)]);
    backend.on("GET", "/me/subscription", [ok(r#"{"premium":false}"#)]);
    backend.on("POST", "/auth/logout", [ok("{}")]);
    let server = backend.serve().await;
    let status = Server::closed().await;
    let root = dir.path();
    let api = Api::new(net(root), endpoints(&server.base, &server.base, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let opener = Arc::new(TestOpener::default());
    let config = Config {
        version: "0.1.0".into(),
        data_dir: root.join("data"),
        cache_dir: root.join("cache"),
    };
    let ports = Ports {
        window: Arc::new(NoWindow),
        opener: opener.clone(),
        picker: Arc::new(NoPicker),
    };
    let mut builder = App::builder(config, tokio::runtime::Handle::current(), ports);
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let link = sc_link::register_with_clock(
        &mut builder,
        &store,
        &api,
        &auth,
        sealed,
        Arc::new(clock.clone()),
    )
    .unwrap();
    let app = builder.build();
    Rig {
        app,
        link,
        auth,
        clock,
        server,
        backend,
        opener,
        dir,
    }
}

impl Rig {
    pub async fn call(&self, method: &str, args: Value) -> Value {
        self.app
            .dispatch(method, args)
            .await
            .unwrap_or_else(|error| panic!("{method} failed: {error:?}"))
    }

    pub fn slice(&self, key: &str) -> Value {
        self.app
            .store()
            .get(key)
            .map_or(Value::Null, |found| (*found.value).clone())
    }

    pub fn version(&self, key: &str) -> u64 {
        self.app.store().get(key).map_or(0, |found| found.version)
    }

    pub async fn until(&self, key: &str, what: &str, done: impl Fn(&Value) -> bool) -> Value {
        let mut changes = self.app.store().bus().subscribe();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        loop {
            let now = self.slice(key);
            if done(&now) {
                return now;
            }
            if tokio::time::timeout_at(deadline, changes.recv())
                .await
                .is_err()
            {
                panic!("{what}: {key} is {now}");
            }
        }
    }

    pub async fn fire(&self) -> u64 {
        tokio::time::timeout(Duration::from_secs(10), self.clock.fire())
            .await
            .expect("nobody is waiting on the clock")
    }

    pub async fn jump(&self, ms: u64) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while self.clock.sleepers() == 0 {
            assert!(
                tokio::time::Instant::now() < deadline,
                "nobody is waiting on the clock"
            );
            tokio::task::yield_now().await;
        }
        self.clock.advance(ms);
    }

    pub async fn until_profile(&self) {
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while self.auth.session().user.is_none() {
            assert!(
                tokio::time::Instant::now() < deadline,
                "the profile never loaded"
            );
            tokio::task::yield_now().await;
        }
    }

    pub async fn until_token(&self, what: &str, token: &str) {
        let mut tokens = self.auth.token();
        let wait = tokens.wait_for(|now| now.as_deref() == Some(token));
        tokio::time::timeout(Duration::from_secs(10), wait)
            .await
            .unwrap_or_else(|_| panic!("{what}: the session is {:?}", self.auth.token().borrow()))
            .unwrap();
    }

    pub fn hits(&self, method: &str, path: &str) -> Vec<Hit> {
        self.server
            .hits()
            .into_iter()
            .filter(|hit| hit.method == method && hit.path.split('?').next() == Some(path))
            .collect()
    }

    pub fn opened(&self) -> Vec<String> {
        self.opener.opened.lock().unwrap().clone()
    }

    pub fn events(&self) -> Receiver<Change> {
        self.app.store().bus().subscribe()
    }
}

pub fn drain(events: &mut Receiver<Change>, name: &str) -> Vec<Value> {
    let mut found = Vec::new();
    while let Ok(change) = events.try_recv() {
        if let Change::Event(event) = change
            && &*event.name == name
        {
            found.push((*event.payload).clone());
        }
    }
    found
}

pub fn iso(ms: u64) -> String {
    chrono::DateTime::from_timestamp_millis(ms as i64)
        .unwrap()
        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

pub const TOKEN: &str = "abcdefghijklmnopqrstuvwx0123456789_-";
