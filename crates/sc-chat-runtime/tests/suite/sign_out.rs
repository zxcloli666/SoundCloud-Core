use crate::support;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sc_chat::store::Store;
use sc_chat::testkit::fixtures::summary;
use sc_chat::{ChatPhase, KeyName, KeyStore};
use support::{Kit, Os, phase};

const MARKER: &str = "signed-out";

#[tokio::test]
async fn a_chat_log_out_survives_a_restart_on_the_same_dir() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    runtime.log_out().await.unwrap();
    phase(&mut status, ChatPhase::Unbound).await;
    assert!(kit.dir.join(MARKER).exists());
    assert_eq!(kit.calls("DELETE", "/chat/devices/me"), 1);
    assert!(kit.vault.names().is_empty());
    drop(runtime);

    let calls = kit.server.calls().len();
    let asks = kit.vault.asks();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Unbound).await;
    assert_eq!(kit.server.calls().len(), calls);
    assert_eq!(kit.vault.asks(), asks);

    kit.script_ready();
    kit.sign_in("new-session");
    phase(&mut status, ChatPhase::Ready).await;
    assert!(!kit.dir.join(MARKER).exists());
}

#[tokio::test]
async fn a_chat_log_out_is_kept_when_the_same_session_comes_back_after_a_restart() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;
    runtime.log_out().await.unwrap();
    phase(&mut status, ChatPhase::Unbound).await;
    drop(runtime);

    kit.sign_out();
    let calls = kit.server.calls().len();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::SignedOut).await;
    kit.sign_in(support::TOKEN);
    phase(&mut status, ChatPhase::Unbound).await;
    assert_eq!(kit.server.calls().len(), calls);
    assert!(kit.dir.join(MARKER).exists());

    kit.script_ready();
    kit.sign_in("new-session");
    phase(&mut status, ChatPhase::Ready).await;
}

#[tokio::test]
async fn a_log_out_marks_the_session_before_the_device_goes() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let removed = kit.held.hold("DELETE", "/chat/devices/me");
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    let marker = kit.dir.join(MARKER);
    let watch = async {
        removed.reached().await;
        let marked = marker.exists();
        removed.open();
        marked
    };
    let (out, marked) = tokio::join!(runtime.log_out(), watch);

    out.unwrap();
    assert!(marked);
}

#[tokio::test]
async fn a_sign_out_while_the_store_opens_sends_nothing_for_the_old_session() {
    let kit = Kit::signed_in();
    let session = kit.session.clone();
    let fired = Arc::new(AtomicBool::new(false));
    let once = fired.clone();
    kit.vault.on_ask(move || {
        if !once.swap(true, Ordering::SeqCst) {
            session.send_replace(None);
        }
    });
    let runtime = kit.start();
    let mut status = runtime.status();

    let out = phase(&mut status, ChatPhase::SignedOut).await;

    assert!(fired.load(Ordering::SeqCst));
    assert!(kit.server.calls().is_empty());
    assert_eq!(out.chat.device_id, None);
}

#[tokio::test]
async fn signing_out_removes_the_orphans_next_to_the_store() {
    let kit = Kit::signed_in();
    kit.script_ready();
    std::fs::create_dir_all(&kit.dir).unwrap();
    for name in [
        "chat.db.orphan-5",
        "chat.db.orphan-5-wal",
        "chat.db.orphan-6-shm",
    ] {
        std::fs::write(kit.dir.join(name), b"old metadata").unwrap();
    }
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;

    kit.sign_out();
    phase(&mut status, ChatPhase::SignedOut).await;

    kit.vault
        .until("the device keys are gone", |vault| vault.names().is_empty())
        .await;
    assert!(
        kit.database_files()
            .iter()
            .all(|name| !name.contains(".orphan-")),
        "{:?}",
        kit.database_files()
    );
}

#[tokio::test]
async fn a_sign_out_with_no_store_open_deletes_the_database() {
    let kit = Kit::signed_in();
    std::fs::create_dir_all(&kit.dir).unwrap();
    let master = [7; 32];
    let store = Store::open(&kit.dir.join("chat.db"), &master).unwrap();
    store
        .put_conversations(&[summary(uuid::Uuid::new_v4(), 3)])
        .unwrap();
    drop(store);
    kit.vault.save(KeyName::Database, &master).unwrap();
    kit.vault.set_os(Os::Denies);
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::KeychainDenied).await;

    kit.sign_out();
    phase(&mut status, ChatPhase::SignedOut).await;

    assert!(
        kit.database_files().is_empty(),
        "{:?}",
        kit.database_files()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_sign_out_erases_the_keys_even_when_an_orphan_cannot_go() {
    use std::fs::Permissions;
    use std::os::unix::fs::PermissionsExt;

    struct Locked(std::path::PathBuf);

    impl Drop for Locked {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, Permissions::from_mode(0o755));
        }
    }

    let kit = Kit::signed_in();
    kit.script_ready();
    let runtime = kit.start();
    let mut status = runtime.status();
    phase(&mut status, ChatPhase::Ready).await;
    std::fs::write(kit.dir.join("chat.db.orphan-5"), b"old metadata").unwrap();
    std::fs::set_permissions(&kit.dir, Permissions::from_mode(0o555)).unwrap();
    let _locked = Locked(kit.dir.clone());

    kit.sign_out();

    kit.vault
        .until("the device keys are gone", |vault| vault.names().is_empty())
        .await;
    assert!(kit.dir.join("chat.db.orphan-5").exists());
}
