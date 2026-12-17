#![allow(dead_code)]

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Hit, Reply, Server, app_builder, endpoints, net};
use sc_app::App;
use sc_auth::{Auth, AuthChange, AuthSession, register};
use sc_store::Store;
use tokio::sync::broadcast::Receiver;

pub const USER: &str = r#"{"id":7,"urn":"soundcloud:users:7","username":"loli"}"#;

#[derive(Clone, Default)]
pub struct Script(Arc<Mutex<HashMap<String, VecDeque<Reply>>>>);

impl Script {
    pub fn on(self, path: &str, replies: impl IntoIterator<Item = Reply>) -> Self {
        self.0
            .lock()
            .unwrap()
            .insert(path.to_string(), replies.into_iter().collect());
        self
    }

    pub async fn serve(&self) -> Server {
        let script = self.clone();
        Server::start(move |hit| script.answer(hit)).await
    }

    fn answer(&self, hit: &Hit) -> Reply {
        let path = hit.path.split('?').next().unwrap_or_default();
        let mut paths = self.0.lock().unwrap();
        let Some(queue) = paths.get_mut(path) else {
            return Reply::json(200, "{}");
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

pub fn status(code: u16) -> Reply {
    Reply::json(code, r#"{"error":"test"}"#)
}

pub struct Rig {
    pub api: Api,
    pub auth: Auth,
    pub app: App,
}

pub async fn rig(root: &Path, main: &Server, star: &Server) -> Rig {
    rig_at(root, &main.base, &star.base).await
}

pub async fn rig_at(root: &Path, main: &str, star: &str) -> Rig {
    let status = Server::closed().await;
    let api = Api::new(net(root), endpoints(main, star, &status));
    let store = Store::new(root.join("state"), tokio::runtime::Handle::current())
        .with_throttle(Duration::from_millis(20));
    let mut builder = app_builder(root);
    let auth = register(&mut builder, &store, &api).unwrap();
    let app = builder.build();
    Rig { api, auth, app }
}

pub async fn settle(auth: &Auth, check: impl Fn(&AuthSession) -> bool) -> AuthSession {
    for _ in 0..1000 {
        let session = auth.session();
        if check(&session) {
            return session;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the session never settled: {:?}", auth.session());
}

pub async fn quiet_for(millis: u64) {
    tokio::time::sleep(Duration::from_millis(millis)).await;
}

pub fn drain(changes: &mut Receiver<AuthChange>) -> Vec<AuthChange> {
    std::iter::from_fn(|| changes.try_recv().ok()).collect()
}

pub async fn recv_until(changes: &mut Receiver<AuthChange>, wanted: AuthChange) -> Vec<AuthChange> {
    let mut seen = drain(changes);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !seen.contains(&wanted) {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        match tokio::time::timeout(remaining, changes.recv()).await {
            Ok(Ok(change)) => seen.push(change),
            Ok(Err(error)) => {
                panic!("auth changes channel closed before {wanted:?}: {error} (saw {seen:?})")
            }
            Err(_) => panic!("timed out waiting for {wanted:?} (saw {seen:?})"),
        }
    }
    seen.extend(drain(changes));
    seen
}
