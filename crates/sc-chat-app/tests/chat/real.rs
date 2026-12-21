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
use sc_chat_app::{Chat, Deps, Origins, register};
use sc_chat_runtime::SystemClock;
use sc_store::Store;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::real_photo::photo_round_trip;
use crate::support::{Badges, TestVault, ids, text, until};

pub const LIMIT: Duration = Duration::from_secs(30);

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
    sql(&format!(
        "INSERT INTO subscriptions (user_urn, exp_date) VALUES ('soundcloud:users:{user_id}', extract(epoch FROM now())::bigint + 86400)"
    ));
    let session = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO sessions (id, soundcloud_connection_id, chat_bind) VALUES ('{session}', '{connection}', decode('{}', 'hex'))",
        hex(&bind)
    ));
    session
}

pub fn read(app: &App, key: &str) -> Option<Value> {
    app.store().get(key).map(|found| (*found.value).clone())
}

fn shown(app: &App, conv: Uuid, body: &str) -> Option<Value> {
    let thread = read(app, &format!("chat_thread:{conv}"))?;
    thread["rows"]
        .as_array()?
        .iter()
        .filter_map(|row| row.as_str()?.strip_prefix("msg:"))
        .filter_map(|id| read(app, &format!("chat_msg:{conv}:{id}")))
        .find(|msg| text(msg) == body)
}

async fn shown_until(
    app: &App,
    conv: Uuid,
    what: &str,
    body: &str,
    done: impl Fn(&Value) -> bool,
) -> Value {
    let key = format!("chat_thread:{conv}");
    until(app, &key, what, LIMIT, |_: &Value| {
        shown(app, conv, body).is_some_and(|msg| done(&msg))
    })
    .await;
    shown(app, conv, body).unwrap()
}

async fn send(app: &App, conv: Uuid, body: &str) {
    let caret = body.encode_utf16().count();
    let typed = json!({"conv": conv, "text": body, "caret": caret});
    app.dispatch("chat.compose_text", typed).await.unwrap();
    app.dispatch("chat.compose_send", json!({"conv": conv}))
        .await
        .unwrap();
}

async fn search(app: &App, word: &str, conv: Option<Uuid>) -> Vec<Value> {
    app.dispatch("chat.search", json!({"query": word, "conv": conv}))
        .await
        .unwrap();
    let found: Value = until(app, "chat.search", "the search", LIMIT, |search: &Value| {
        search["query"] == word && search["conv"] == json!(conv) && search["state"] == "done"
    })
    .await;
    found["hits"]
        .as_array()
        .unwrap()
        .iter()
        .map(|hit| hit["seq"].clone())
        .collect()
}

async fn saved_round_trip(app: &App, conv: Uuid) {
    app.dispatch("chat.open", json!({"conv": conv}))
        .await
        .unwrap();
    let key = format!("chat_thread:{conv}");
    until(app, &key, "the saved thread", LIMIT, |thread: &Value| {
        thread["load"] == "ready"
    })
    .await;
    let word = format!("kiwi{}", now_ms() % 100_000);
    let body = format!("real run {word}");
    send(app, conv, &body).await;
    let sent = shown_until(app, conv, "the ack", &body, |msg| msg["seq"].is_number()).await;
    assert_eq!(sent["mine"], true);
    let id = sent["client_id"].clone();
    let seq = sent["seq"].clone();

    app.dispatch("chat.compose_edit", json!({"conv": conv, "client_id": id}))
        .await
        .unwrap();
    let edited = format!("{body} edited");
    send(app, conv, &edited).await;
    let changed = shown_until(app, conv, "the edit", &edited, |msg| {
        msg["edited_at"].is_number()
    })
    .await;
    assert_eq!(changed["client_id"], id);

    app.dispatch("chat.seen", json!({"conv": conv, "seq": seq}))
        .await
        .unwrap();
    let row = format!("chat_conv:{conv}");
    until(app, &row, "the read mark", LIMIT, |conv: &Value| {
        conv["unread"] == 0
    })
    .await;
    assert!(search(app, &word, None).await.contains(&seq));

    let gone = json!({"conv": conv, "client_ids": [id], "for_all": false});
    app.dispatch("chat.delete", gone).await.unwrap();
    until(app, &key, "the delete", LIMIT, |_: &Value| {
        shown(app, conv, &edited).is_none()
    })
    .await;
    assert!(!search(app, &word, Some(conv)).await.contains(&seq));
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
        notifier: Arc::new(sc_notify::NoopNotifier),
        library: None,
    };
    let mut builder = builder.module(register(deps));
    let sealed = builder.state::<Chat>().unwrap().runtime().clone();
    sc_link::register(&mut builder, &store, &api, &auth, Some(sealed)).unwrap();
    let app = builder.build();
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
    assert!(config["text_max"].as_u64().unwrap() > 0);
    let created = app
        .dispatch(
            "chat.create",
            json!({"kind": "self", "members": [], "title": null}),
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
    saved_round_trip(&app, saved).await;
    photo_round_trip(&app, saved).await;
    let unknown = Request {
        path: format!("{}/image", Uuid::new_v4()),
        ..Request::default()
    };
    assert_eq!(app.serve("chatmedia", unknown).await.status, 404);

    app.dispatch("chat.logout", Value::Null).await.unwrap();
    let out = status(&app, "the chat signs out", "unbound").await;
    assert_eq!(out["gate"], "relogin");
}
