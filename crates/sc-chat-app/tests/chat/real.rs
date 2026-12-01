use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_app::{App, Request};
use sc_chat::api::wire::RegisterDevice;
use sc_chat::channel::DEV_OCK_ENV;
use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::prost::Message;
use sc_chat_app::{Deps, Origins, register};
use sc_chat_runtime::SystemClock;
use sc_store::Store;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::support::{Badges, TestVault, ids, until};

const LIMIT: Duration = Duration::from_secs(30);

fn need(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set, see sc-chat tests/integration/README.md"))
}

fn sql(statement: &str) -> String {
    let psql = need("CHAT_IT_PSQL");
    let words: Vec<&str> = psql.split_whitespace().collect();
    let output = Command::new(words[0])
        .args(&words[1..])
        .args(["-v", "ON_ERROR_STOP=1", "-qAt", "-c", statement])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bound_session(vault: &TestVault, user_id: &str) -> Uuid {
    let (device_id, keys) = DeviceKeys::load_or_create(vault).unwrap();
    let bind = keys.bind(device_id, now_ms()).unwrap().encode_to_vec();
    let connection = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO soundcloud_connections (id, soundcloud_user_id, username, access_token, refresh_token, expires_at, scope) VALUES ('{connection}', '{user_id}', 'app-it', 'it', 'it', now() + interval '30 days', 'non-expiring')"
    ));
    let session = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO sessions (id, soundcloud_connection_id, chat_bind) VALUES ('{session}', '{connection}', decode('{}', 'hex'))",
        hex(&bind)
    ));
    session
}

async fn status(app: &App, what: &str, phase: &str) -> Value {
    until(app, "chat.status", what, LIMIT, |status: &Value| {
        status["phase"] == phase
    })
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs the Backend chat-it stack, see sc-chat tests/integration/README.md"]
async fn the_module_comes_up_on_the_dev_stack() {
    let origin = need("CHAT_IT_ORIGIN");
    need(DEV_OCK_ENV);
    let user_id = format!("{}", now_ms() * 100 + 42);
    let vault = Arc::new(TestVault::default());
    let session = bound_session(&vault, &user_id);
    let root = tempfile::tempdir().unwrap();
    let closed = Server::closed().await;
    let net = net(root.path());
    let api = Api::new(net.clone(), endpoints(&closed, &closed, &closed));
    let store = Store::new(root.path().join("state"), tokio::runtime::Handle::current());
    let mut builder = app_builder(root.path());
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    let deps = Deps {
        dir: root.path().join("chat"),
        device: RegisterDevice {
            platform: "macos".into(),
            name: "app-it".into(),
            app_version: "1.0.0".into(),
            caps: Vec::new(),
        },
        vault,
        clock: Arc::new(SystemClock),
        origins: Origins::fixed(&origin),
        ock: None,
        wake: true,
        public_watch: false,
        net,
        auth: auth.clone(),
        badge: Arc::new(Badges::default()),
    };
    let app = builder.module(register(deps)).build();
    status(&app, "signed out first", "signed_out").await;

    auth.set_session(&session.to_string()).await.unwrap();

    let ready = status(&app, "the chat comes up", "ready").await;
    assert_eq!(ready["user"], user_id);
    assert_eq!(ready["gate"], "open");
    let config: Value = until(
        &app,
        "chat.config",
        "the config",
        LIMIT,
        |config: &Value| config["enabled"] == true,
    )
    .await;
    assert!(config["textMax"].as_u64().unwrap() > 0);
    let created = app
        .dispatch(
            "chat.create",
            json!({"kind": "saved", "members": [], "title": null}),
        )
        .await
        .unwrap();
    let saved: Uuid = serde_json::from_value(created).unwrap();
    until(
        &app,
        "chat.list",
        "the saved chat is listed",
        LIMIT,
        |list: &Value| ids(list).contains(&saved),
    )
    .await;
    let unknown = Request {
        path: format!("{}/image", Uuid::new_v4()),
        ..Request::default()
    };
    assert_eq!(app.serve("chatmedia", unknown).await.status, 404);

    app.dispatch("chat.logout", Value::Null).await.unwrap();
    let out = status(&app, "the chat signs out", "unbound").await;
    assert_eq!(out["gate"], "relogin");
}
