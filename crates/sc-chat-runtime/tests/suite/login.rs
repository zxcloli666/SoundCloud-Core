use crate::support;

use std::sync::Arc;

use sc_chat::crypto::DeviceKeys;
use sc_chat::sc_chat_wire::bind::verify_bind;
use sc_chat::sc_chat_wire::sign::verify_request;
use sc_chat::{
    ChatError, KeyStorage, LinkMode, LinkState, LoginState, LoginStep, LoginTarget, Tier,
};
use sc_chat_runtime::choose_plan;
use serde_json::json;
use support::{Kit, Origin, Os, REQUEST, Reply, SESSION, begun, clock_answer, pending};

fn direct(script: Vec<Reply>) -> Arc<Origin> {
    Origin::new(vec![Tier::Direct], script)
}

#[tokio::test]
async fn a_relogin_binds_this_device_to_the_current_session() {
    let kit = Kit::new();
    let origin = direct(vec![begun()]);
    let runtime = kit.start_sealed(&origin, None);
    kit.sign_in(SESSION);

    let begun = runtime.login_begin(LoginTarget::Current).await.unwrap();
    assert_eq!(begun.login_request_id, REQUEST);

    let (id, keys) = DeviceKeys::load_or_create(kit.vault.as_ref()).unwrap();
    origin.seen(|seen| {
        let inner = &seen[0].inner;
        let bind = inner.bind.as_ref().unwrap();
        verify_bind(bind).unwrap();
        verify_request(&bind.auth_pub, inner, &seen[0].enc).unwrap();
        assert_eq!(bind.device_id, id.to_string());
        assert_eq!(bind.auth_pub, keys.auth_public());
        assert_eq!(inner.session_id.as_deref(), Some(SESSION));
        assert_eq!(inner.device_id, None);
        assert_eq!(inner.path, "/auth/login");
    });
}

#[tokio::test]
async fn a_fresh_login_carries_no_session_and_a_current_one_needs_it() {
    let kit = Kit::new();
    let origin = direct(vec![begun()]);
    let runtime = kit.start_sealed(&origin, None);

    let refused = runtime.login_begin(LoginTarget::Current).await;
    assert_eq!(refused.err(), Some(ChatError::NotReady));
    assert_eq!(origin.count(), 0);
    assert_eq!(
        runtime.link_create(LinkMode::Push).await.err(),
        Some(ChatError::NotReady)
    );
    assert_eq!(
        runtime.link_claim(LinkMode::Pull, "token").await.err(),
        Some(ChatError::NotReady)
    );
    assert_eq!(origin.count(), 0);

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    assert_eq!(origin.seen(|seen| seen[0].inner.session_id.clone()), None);
}

#[tokio::test]
async fn a_clock_answer_is_sent_again_once_with_the_server_time() {
    let kit = Kit::new();
    let now = sc_chat::testkit::START_MS;
    let ahead = now + 600_000;
    let origin = Origin::new(
        vec![Tier::Direct, Tier::Relay],
        vec![clock_answer(Some(ahead)), begun()],
    );
    let runtime = kit.start_sealed(&origin, None);

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    origin.seen(|seen| {
        assert_eq!(seen.len(), 2);
        assert!(seen.iter().all(|sent| sent.tier == Tier::Direct));
        assert_eq!(seen[0].inner.ts_ms, now as u64);
        assert_eq!(seen[1].inner.ts_ms, ahead as u64);
        assert_ne!(seen[0].enc, seen[1].enc);
    });
}

#[tokio::test]
async fn a_clock_answer_without_server_time_keeps_the_clock() {
    let kit = Kit::new();
    let origin = direct(vec![clock_answer(None), begun()]);
    let runtime = kit.start_sealed(&origin, None);

    let first = runtime.login_begin(LoginTarget::Fresh).await;
    assert_eq!(first.err(), Some(ChatError::Clock { server_now: 0 }));
    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    origin.seen(|seen| {
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].inner.ts_ms, seen[0].inner.ts_ms);
    });
}

#[tokio::test]
async fn a_forged_answer_moves_on_and_the_tier_that_answered_leads() {
    let kit = Kit::new();
    let origin = Origin::new(
        vec![Tier::Direct, Tier::Relay, Tier::Pro],
        vec![Reply::Forged, Reply::Down, begun(), pending()],
    );
    let runtime = kit.start_sealed(&origin, None);

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    let polled = runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(polled.status, LoginState::Pending);
    assert_eq!(polled.step, Some(LoginStep::Token));

    origin.seen(|seen| {
        let tiers: Vec<Tier> = seen.iter().map(|sent| sent.tier).collect();
        assert_eq!(tiers, [Tier::Direct, Tier::Relay, Tier::Pro, Tier::Pro]);
        let first = seen[0].inner.bind.as_ref().unwrap();
        let last = seen[3].inner.bind.as_ref().unwrap();
        assert_eq!(first.auth_pub, last.auth_pub);
        assert_eq!(seen[3].inner.query, format!("id={REQUEST}"));
    });
}

#[tokio::test]
async fn every_tier_down_leaves_the_plain_flow() {
    let kit = Kit::new();
    let origin = Origin::new(
        vec![Tier::Direct, Tier::Relay],
        vec![Reply::Down, Reply::Forged],
    );
    let runtime = kit.start_sealed(&origin, None);

    let result = runtime.login_begin(LoginTarget::Fresh).await;
    assert_eq!(result.err(), Some(ChatError::Crypto));
}

#[tokio::test]
async fn a_poll_of_a_finished_flow_lets_it_go() {
    let kit = Kit::new();
    let done = json!({ "status": "completed", "sessionId": "s-1", "username": "neo" });
    let origin = direct(vec![
        begun(),
        Reply::Answer(200, done.to_string()),
        pending(),
    ]);
    let runtime = kit.start_sealed(&origin, None);

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    let polled = runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(polled.status, LoginState::Completed);
    assert_eq!(polled.session_id.as_deref(), Some("s-1"));
    assert_eq!(polled.username.as_deref(), Some("neo"));

    runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(kit.vault.sweeps(), 2);
}

#[tokio::test]
async fn a_poll_id_that_is_not_a_uuid_never_leaves() {
    let kit = Kit::new();
    let origin = direct(Vec::new());
    let runtime = kit.start_sealed(&origin, None);

    let result = runtime.login_poll("x\nid=other").await;
    assert_eq!(result.err(), Some(ChatError::Invalid));
    assert_eq!(runtime.link_poll("").await.err(), Some(ChatError::Invalid));
    assert_eq!(origin.count(), 0);
}

#[tokio::test]
async fn two_flows_at_first_start_share_one_device() {
    let kit = Kit::new();
    let origin = direct(vec![begun(), begun()]);
    let runtime = kit.start_sealed(&origin, None);

    let (login, link) = tokio::join!(
        runtime.login_begin(LoginTarget::Fresh),
        runtime.login_begin(LoginTarget::Fresh)
    );
    login.unwrap();
    link.unwrap();

    let (id, keys) = DeviceKeys::load_or_create(kit.vault.as_ref()).unwrap();
    origin.seen(|seen| {
        assert_eq!(seen.len(), 2);
        for sent in seen {
            let bind = sent.inner.bind.as_ref().unwrap();
            assert_eq!(bind.device_id, id.to_string());
            assert_eq!(bind.auth_pub, keys.auth_public());
        }
    });
}

#[tokio::test]
async fn a_pull_claim_from_the_source_is_sealed_with_its_session() {
    let kit = Kit::new();
    let claimed = json!({ "sessionId": SESSION, "mode": "pull" });
    let origin = direct(vec![Reply::Answer(200, claimed.to_string())]);
    let runtime = kit.start_sealed(&origin, None);
    kit.sign_in(SESSION);

    let claimed = runtime.link_claim(LinkMode::Pull, "claim-7").await.unwrap();
    assert_eq!(claimed.mode, LinkMode::Pull);

    origin.seen(|seen| {
        let inner = &seen[0].inner;
        let bind = inner.bind.as_ref().unwrap();
        verify_request(&bind.auth_pub, inner, &seen[0].enc).unwrap();
        assert_eq!(inner.method, "POST");
        assert_eq!(inner.path, "/auth/link/claim");
        assert_eq!(inner.session_id.as_deref(), Some(SESSION));
        let body: serde_json::Value = serde_json::from_slice(&inner.body).unwrap();
        assert_eq!(body["claimToken"], "claim-7");
    });
}

#[tokio::test]
async fn a_push_link_is_created_with_the_session_and_polled_to_its_end() {
    let kit = Kit::new();
    let created = json!({
        "linkRequestId": REQUEST,
        "claimToken": "tok",
        "expiresAt": 1_760_000_000_000_i64,
        "mode": "push",
    });
    let claimed = json!({ "status": "claimed", "mode": "push", "sessionId": "s-2" });
    let origin = direct(vec![
        Reply::Answer(200, created.to_string()),
        Reply::Answer(200, claimed.to_string()),
    ]);
    let runtime = kit.start_sealed(&origin, None);
    kit.sign_in(SESSION);

    let made = runtime.link_create(LinkMode::Push).await.unwrap();
    assert_eq!(made.mode, LinkMode::Push);
    assert_eq!(made.expires_at, 1_760_000_000_000);
    let polled = runtime.link_poll(REQUEST).await.unwrap();
    assert_eq!(polled.status, LinkState::Claimed);
    assert_eq!(polled.session_id.as_deref(), Some("s-2"));

    origin.seen(|seen| {
        assert_eq!(seen[0].inner.session_id.as_deref(), Some(SESSION));
        let body: serde_json::Value = serde_json::from_slice(&seen[0].inner.body).unwrap();
        assert_eq!(body, json!({ "mode": "push" }));
        assert_eq!(seen[1].inner.session_id, None);
    });
}

#[tokio::test]
async fn held_flows_end_after_twenty_minutes_and_with_a_sign_out() {
    let kit = Kit::new();
    let main = direct(vec![begun(), pending(), pending()]);
    let star = Origin::beside(&main, vec![Reply::Down]);
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    assert_eq!(kit.vault.sweeps(), 1);
    kit.clock.advance(19 * 60_000);
    runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(kit.vault.sweeps(), 1);

    kit.clock.advance(2 * 60_000);
    runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(kit.vault.sweeps(), 2);
    assert_eq!((main.count(), star.count()), (3, 0));
}

#[tokio::test]
async fn a_sign_out_drops_every_held_flow() {
    let kit = Kit::signed_in();
    kit.script_ready();
    let main = direct(vec![begun(), pending(), pending()]);
    let runtime = kit.start_sealed(&main, None);
    let mut status = runtime.status();
    support::phase(&mut status, sc_chat::ChatPhase::Ready).await;

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    let swept = kit.vault.sweeps();
    runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(kit.vault.sweeps(), swept);
    kit.sign_out();
    support::phase(&mut status, sc_chat::ChatPhase::SignedOut).await;

    runtime.login_poll(REQUEST).await.unwrap();
    assert_eq!(kit.vault.sweeps(), swept + 1);
}

#[tokio::test]
async fn a_refused_store_stays_refused_until_a_retry_and_then_the_start_goes_through() {
    let kit = Kit::new();
    kit.vault.set_os(Os::Denies);
    let origin = direct(vec![begun()]);
    let runtime = kit.start_sealed(&origin, None);

    let refused = runtime.login_begin(LoginTarget::Fresh).await;
    assert_eq!(refused.err(), Some(ChatError::KeychainDenied));
    kit.vault.set_os(Os::Works);
    let still = runtime.login_begin(LoginTarget::Fresh).await;
    assert_eq!(still.err(), Some(ChatError::KeychainDenied));
    assert_eq!(origin.count(), 0);

    runtime.retry_keychain();
    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    assert_eq!(origin.count(), 1);
    assert_eq!(kit.vault.names().len(), 3);
}

#[tokio::test]
async fn a_refused_store_ends_on_the_file_vault_after_the_reset_the_login_runs() {
    let kit = Kit::new();
    kit.vault.set_os(Os::Denies);
    let origin = direct(vec![begun()]);
    let runtime = kit.start_sealed(&origin, None);
    assert_eq!(
        runtime.login_begin(LoginTarget::Fresh).await.err(),
        Some(ChatError::KeychainDenied)
    );

    runtime.reset_keys().await.unwrap();
    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    assert_eq!(
        kit.vault.resets(),
        [choose_plan(false, cfg!(windows), KeyStorage::Os, false)]
    );
    assert_eq!(kit.vault.file_names(), 3);
    assert_eq!(origin.count(), 1);
}
