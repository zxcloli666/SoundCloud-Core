use crate::common;

use std::fs;
use std::path::Path;

use sc_api::Session;
use sc_api::testing::Server;

use common::{Script, USER, ok, rig, settle};

const SESSION_FILE: &str = r#"{"token":"old-token","premium":true}"#;
const ZUSTAND_FILE: &str = r#"{"state":{"sessionId":"zustand-token"},"version":0}"#;

fn write_old(root: &Path, session: Option<&str>, zustand: Option<&str>) {
    let data = root.join("data");
    fs::create_dir_all(&data).unwrap();
    if let Some(body) = session {
        fs::write(data.join("auth_session.json"), body).unwrap();
    }
    if let Some(body) = zustand {
        fs::write(data.join("sc-auth.json"), body).unwrap();
    }
}

fn old_files(root: &Path) -> Vec<Option<String>> {
    ["auth_session.json", "sc-auth.json"]
        .map(|name| fs::read_to_string(root.join("data").join(name)).ok())
        .to_vec()
}

async fn backend() -> Server {
    Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":true}"#)])
        .serve()
        .await
}

#[tokio::test]
async fn the_old_session_file_is_imported_once_and_never_written() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), Some(SESSION_FILE), Some(ZUSTAND_FILE));
    let before = old_files(dir.path());
    let main = backend().await;
    let star = backend().await;

    let first = rig(dir.path(), &main, &star).await;
    assert!(first.auth.logged_in());
    assert!(first.auth.premium());
    assert_eq!(
        first.api.session(),
        Some(Session {
            token: "old-token".to_string(),
            premium: true,
        })
    );
    settle(&first.auth, |session| session.validated).await;
    first.auth.logout().await;
    assert_eq!(old_files(dir.path()), before);
    drop(first);

    let second = rig(dir.path(), &main, &star).await;
    assert!(!second.auth.logged_in());
    assert_eq!(second.api.session(), None);
    assert_eq!(old_files(dir.path()), before);
}

#[tokio::test]
async fn the_zustand_file_is_read_when_the_session_file_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    write_old(dir.path(), None, Some(ZUSTAND_FILE));
    let main = Script::default()
        .on("/me", [ok(USER)])
        .on("/me/subscription", [ok(r#"{"premium":false}"#)])
        .serve()
        .await;
    let star = Server::start(|_| ok("{}")).await;

    let rig = rig(dir.path(), &main, &star).await;

    assert_eq!(
        rig.api.session(),
        Some(Session {
            token: "zustand-token".to_string(),
            premium: false,
        })
    );
    let session = settle(&rig.auth, |session| session.validated).await;
    assert_eq!(session.user.unwrap().user.username, "loli");
    assert_eq!(main.hits()[0].header("x-session-id"), Some("zustand-token"));
}

#[tokio::test]
async fn placeholder_tokens_in_old_files_are_not_sessions() {
    let dir = tempfile::tempdir().unwrap();
    write_old(
        dir.path(),
        Some(r#"{"token":"undefined","premium":true}"#),
        Some(r#"{"state":{"sessionId":"null"},"version":0}"#),
    );
    let main = backend().await;
    let star = backend().await;

    let rig = rig(dir.path(), &main, &star).await;

    assert!(!rig.auth.logged_in());
    assert!(!rig.auth.premium());
    assert_eq!(rig.api.session(), None);
    assert!(!rig.auth.session().logged_in);
}
