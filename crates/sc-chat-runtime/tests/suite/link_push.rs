use crate::support;

use std::sync::Arc;

use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::bind::verify_bind;
use sc_chat::sc_chat_wire::sign::verify_request;
use sc_chat::{LinkMode, Tier};
use serde_json::json;
use support::{Kit, Origin, Reply, SESSION};

fn direct(script: Vec<Reply>) -> Arc<Origin> {
    Origin::new(vec![Tier::Direct], script)
}

#[tokio::test]
async fn a_push_claim_from_the_receiving_device_is_sealed_without_a_session() {
    let kit = Kit::new();
    let claimed = json!({ "sessionId": SESSION, "mode": "push" });
    let origin = direct(vec![Reply::Answer(200, claimed.to_string())]);
    let runtime = kit.start_sealed(&origin, None);

    let claimed = runtime
        .link_claim(LinkMode::Push, "push-claim-9")
        .await
        .unwrap();
    assert_eq!(claimed.mode, LinkMode::Push);
    assert_eq!(claimed.session_id, SESSION);

    let (id, keys) = DeviceKeys::load_or_create(kit.vault.as_ref()).unwrap();
    origin.seen(|seen| {
        assert_eq!(seen.len(), 1);
        let inner = &seen[0].inner;
        let bind = inner.bind.as_ref().unwrap();
        verify_bind(bind).unwrap();
        verify_request(&bind.auth_pub, inner, &seen[0].enc).unwrap();
        assert_eq!(bind.device_id, id.to_string());
        assert_eq!(bind.auth_pub, keys.auth_public());
        assert_eq!(inner.method, "POST");
        assert_eq!(inner.path, "/auth/link/claim");
        assert_eq!(inner.session_id, None);
        assert_eq!(inner.device_id, None);
        let body: serde_json::Value = serde_json::from_slice(&inner.body).unwrap();
        assert_eq!(body["claimToken"], "push-claim-9");
    });
}
