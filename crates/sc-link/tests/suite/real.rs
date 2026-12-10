use std::process::Command;
use std::time::Duration;

use sc_api::Api;
use sc_api::testing::{Server, app_builder, endpoints, net};
use sc_app::App;
use sc_auth::Auth;
use sc_store::Store;
use serde_json::{Value, json};
use tokio::time::{Instant, timeout_at};
use uuid::Uuid;

const DEADLINE: Duration = Duration::from_secs(30);
const QUIET: Duration = Duration::from_secs(6);

fn need(name: &str) -> String {
    std::env::var(name)
        .unwrap_or_else(|_| panic!("{name} is not set, run Backend scripts/chat-it.sh up"))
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

fn account() -> (String, Uuid) {
    let user = format!("{}", Uuid::new_v4().as_u128() % 10u128.pow(15));
    let connection = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO soundcloud_connections (id, soundcloud_user_id, username, access_token, refresh_token, expires_at, scope) VALUES ('{connection}', '{user}', 'link-it', 'it', 'it', now() + interval '30 days', 'non-expiring')"
    ));
    (user, connection)
}

fn session(connection: Uuid) -> String {
    let session = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO sessions (id, soundcloud_connection_id) VALUES ('{session}', '{connection}')"
    ));
    session.to_string()
}

fn mobile_profile() {
    let id = Uuid::new_v4();
    sql(&format!(
        "INSERT INTO oauth_apps (id, name, client_id, client_secret, redirect_uri, client_kind, app_id, app_version, user_agent) SELECT '{id}', 'link-it', 'link-it-{id}', 'it', 'https://example.invalid/callback', 'mobile', 'link.it', '1.0', 'link-it' WHERE NOT EXISTS (SELECT 1 FROM oauth_apps WHERE client_kind = 'mobile' AND active)"
    ));
}

struct Side {
    app: App,
    auth: Auth,
    _root: tempfile::TempDir,
}

async fn side(origin: &str) -> Side {
    let root = tempfile::tempdir().unwrap();
    let closed = Server::closed().await;
    let api = Api::new(net(root.path()), endpoints(origin, origin, &closed));
    let store = Store::new(root.path().join("state"), tokio::runtime::Handle::current());
    let mut builder = app_builder(root.path());
    let auth = sc_auth::register(&mut builder, &store, &api).unwrap();
    sc_link::register(&mut builder, &store, &api, &auth, None).unwrap();
    Side {
        app: builder.build(),
        auth,
        _root: root,
    }
}

fn read(app: &App, key: &str) -> Value {
    app.store()
        .get(key)
        .map_or(Value::Null, |found| (*found.value).clone())
}

async fn until(app: &App, key: &str, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let mut changes = app.store().bus().subscribe();
    let deadline = Instant::now() + DEADLINE;
    loop {
        let now = read(app, key);
        if done(&now) {
            return now;
        }
        if timeout_at(deadline, changes.recv()).await.is_err() {
            panic!("{what}: {key} is {now}");
        }
    }
}

async fn stays(app: &App, key: &str, what: &str, holds: impl Fn(&Value) -> bool) {
    let mut changes = app.store().bus().subscribe();
    let end = Instant::now() + QUIET;
    loop {
        let now = read(app, key);
        assert!(holds(&now), "{what}: {key} is {now}");
        if timeout_at(end, changes.recv()).await.is_err() {
            return;
        }
    }
}

async fn token_until(auth: &Auth, what: &str) -> String {
    let mut tokens = auth.token();
    let found = tokio::time::timeout(DEADLINE, tokens.wait_for(Option::is_some))
        .await
        .unwrap_or_else(|_| panic!("{what}: no session"))
        .unwrap()
        .clone();
    found.unwrap()
}

#[tokio::test]
#[ignore = "needs the Backend chat-it stack (CHAT_IT_ORIGIN, CHAT_IT_PSQL) with MOBILE_LINK_ALLOW=all on the full api"]
async fn real() {
    let origin = need("CHAT_IT_ORIGIN");
    need("CHAT_IT_PSQL");
    let (user, connection) = account();
    let mine = session(connection);
    let shower = side(&origin).await;
    let scanner = side(&origin).await;
    scanner.auth.set_session(&mine).await.unwrap();

    shower
        .app
        .dispatch("link.qr_start", json!({ "mode": "pull" }))
        .await
        .unwrap();
    let shown = until(&shower.app, "link.qr", "the code", |view| {
        view["status"] == "pending"
    })
    .await;
    let payload = shown["payload"].as_str().unwrap().to_owned();
    assert!(payload.starts_with("scd://link?token="));
    assert!(shown["matrix"]["size"].as_u64().unwrap() >= 21);
    stays(&shower.app, "link.qr", "the code waits", |view| {
        view["status"] == "pending"
    })
    .await;

    scanner
        .app
        .dispatch("link.approve_scan", json!({ "text": payload }))
        .await
        .unwrap();
    until(&scanner.app, "link.approve", "the scan", |view| {
        view["status"] == "ready"
    })
    .await;
    scanner
        .app
        .dispatch("link.approve_confirm", Value::Null)
        .await
        .unwrap();
    until(&scanner.app, "link.approve", "the approval", |view| {
        view["status"] == "done"
    })
    .await;
    until(&shower.app, "link.qr", "the claim", |view| {
        view["status"] == "claimed"
    })
    .await;
    let linked = token_until(&shower.auth, "the pulled session").await;
    assert_ne!(linked, mine);

    mobile_profile();
    scanner
        .app
        .dispatch("link.phone_open", Value::Null)
        .await
        .unwrap();
    let waiting = until(&scanner.app, "link.phone", "the phone link", |view| {
        view["phase"] == "waiting" || view["phase"] == "failed"
    })
    .await;
    assert_eq!(
        waiting["phase"], "waiting",
        "the phone link did not start for account {user}: the full api needs MOBILE_LINK_ALLOW=all"
    );
    assert!(waiting["account"]["username"].as_str().is_some());
    stays(&scanner.app, "link.phone", "the phone link waits", |view| {
        view["phase"] == "waiting"
    })
    .await;
    scanner
        .app
        .dispatch("link.phone_close", Value::Null)
        .await
        .unwrap();
}
