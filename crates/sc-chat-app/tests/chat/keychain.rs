use serde_json::Value;

use crate::support::{Rig, TestVault};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_denied_keychain_waits_for_a_retry() {
    let rig = Rig::with(TestVault::denying()).await;
    rig.phase("signed_out").await;
    rig.script_ready();
    rig.sign_in().await;

    let denied = rig.phase("keychain_denied").await;
    assert_eq!(denied["gate"], "keychain");
    assert_eq!(denied["shown"], true);
    let asks = rig.vault.asks();
    assert!(asks >= 1);

    rig.vault.grant();
    rig.call("chat.retry_keychain", Value::Null).await;
    let ready = rig.phase("ready").await;
    assert_eq!(ready["gate"], "open");
    assert!(rig.vault.asks() > asks);
}
