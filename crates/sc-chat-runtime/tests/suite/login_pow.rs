use crate::support;

use std::sync::Arc;

use sc_chat::channel::BUSY_RETRY_MS;
use sc_chat::sc_chat_wire::pow::{POW_V, verify};
use sc_chat::sc_chat_wire::proto::Pow;
use sc_chat::{ChatError, LinkMode, LoginTarget, Tier};
use serde_json::json;
use support::{Kit, Origin, REQUEST, Reply, begun, pending, required, switched_off, until};

fn direct(script: Vec<Reply>) -> Arc<Origin> {
    Origin::new(vec![Tier::Direct], script)
}

fn solved(origin: &Origin, at: usize, path: &str) -> Pow {
    origin.seen(|seen| {
        let inner = &seen[at].inner;
        let proof = inner.pow.clone().unwrap();
        let bind = inner.bind.as_ref().unwrap();
        assert_eq!(verify(&proof, &bind.auth_pub, path), Ok(()));
        proof
    })
}

#[tokio::test]
async fn the_first_try_carries_only_the_capability_marker() {
    let kit = Kit::new();
    let main = direct(vec![begun()]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    main.seen(|seen| {
        let marker = seen[0].inner.pow.as_ref().unwrap();
        assert_eq!(marker.v, POW_V);
        assert!(marker.solution.is_empty() && marker.seed.is_empty() && marker.effort == 0);
    });
    assert!(!runtime.status().borrow().checking);
}

#[tokio::test]
async fn a_pow_answer_is_solved_and_resent_to_the_same_origin() {
    let kit = Kit::new();
    let main = direct(vec![required(7, 2), begun()]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));
    let mut status = runtime.status();

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    until(&mut status, "the solver ends", |now| !now.checking).await;
    assert_eq!(star.count(), 0);
    main.seen(|seen| {
        assert_eq!(seen.len(), 2);
        assert_ne!(seen[0].enc, seen[1].enc);
    });
    let proof = solved(&main, 1, "/auth/login");
    assert_eq!((proof.seed, proof.effort), (vec![7; 32], 2));
}

#[tokio::test]
async fn the_solver_shows_in_the_status_while_it_runs() {
    let kit = Kit::new();
    let main = direct(vec![required(7, 2), begun()]);
    let runtime = kit.start_sealed(&main, None);
    let mut status = runtime.status();
    status.mark_unchanged();

    let begun = runtime.login_begin(LoginTarget::Fresh);
    let watch = until(&mut status, "the solver starts", |now| now.checking);
    let (begun, started) = tokio::join!(begun, watch);

    begun.unwrap();
    assert!(started.checking);
    until(&mut status, "the solver ends", |now| !now.checking).await;
}

#[tokio::test]
async fn a_pow_answer_from_star_is_answered_to_star() {
    let kit = Kit::new();
    let main = direct(vec![Reply::Down]);
    let star = Origin::beside(&main, vec![required(5, 2), begun()]);
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    assert_eq!(main.count(), 1);
    assert_eq!(star.count(), 2);
    assert_eq!(solved(&star, 1, "/auth/login").seed, vec![5; 32]);
}

#[tokio::test]
async fn a_risen_effort_is_solved_again() {
    let kit = Kit::new();
    let created = json!({
        "linkRequestId": REQUEST,
        "claimToken": "tok",
        "expiresAt": 1,
        "mode": "pull",
    });
    let main = direct(vec![
        required(7, 2),
        required(7, 6),
        Reply::Answer(200, created.to_string()),
    ]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.link_create(LinkMode::Pull).await.unwrap();

    assert_eq!(solved(&main, 1, "/auth/link/create").effort, 2);
    assert_eq!(solved(&main, 2, "/auth/link/create").effort, 6);
    assert_eq!(star.count(), 0);
}

#[tokio::test]
async fn three_solved_rounds_that_still_fail_are_busy() {
    let kit = Kit::new();
    let main = direct((0..4).map(|_| required(7, 2)).collect());
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));

    let result = runtime.login_begin(LoginTarget::Fresh).await;

    assert_eq!(
        result.err(),
        Some(ChatError::Busy {
            retry_ms: BUSY_RETRY_MS
        })
    );
    assert_eq!(main.count(), 4);
    assert_eq!(star.count(), 0);
}

#[tokio::test]
async fn star_answers_when_every_tier_of_main_misses() {
    let kit = Kit::new();
    let main = Origin::new(
        vec![Tier::Direct, Tier::Relay],
        vec![Reply::Down, Reply::Forged],
    );
    let star = Origin::beside(&main, vec![begun()]);
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    assert_eq!(main.count(), 2);
    assert_eq!(star.count(), 1);
}

#[tokio::test]
async fn a_main_without_a_star_beside_it_reports_its_own_miss() {
    let kit = Kit::new();
    let main = direct(vec![Reply::Down]);
    let runtime = kit.start_sealed(&main, None);

    let result = runtime.login_begin(LoginTarget::Fresh).await;

    assert_eq!(result.err(), Some(ChatError::Offline));
    assert_eq!(main.count(), 1);
}

#[tokio::test]
async fn a_busy_main_does_not_send_the_client_to_star() {
    let kit = Kit::new();
    let busy = Reply::Answer(
        503,
        json!({ "error": "chat_busy", "retry_ms": 900 }).to_string(),
    );
    let main = direct(vec![busy]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));

    let result = runtime.login_begin(LoginTarget::Fresh).await;

    assert_eq!(result.err(), Some(ChatError::Busy { retry_ms: 900 }));
    assert_eq!(star.count(), 0);
}

#[tokio::test]
async fn polls_go_to_the_origin_that_answered_the_start() {
    let kit = Kit::new();
    let main = direct(vec![Reply::Down]);
    let star = Origin::beside(&main, vec![begun(), pending()]);
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();
    runtime.login_poll(REQUEST).await.unwrap();

    assert_eq!(main.count(), 1);
    star.seen(|seen| {
        assert_eq!(seen.len(), 2);
        assert_eq!(seen[1].inner.path, "/auth/login/status");
    });
}

#[tokio::test]
async fn the_server_switch_leaves_for_the_plain_flow_without_trying_star() {
    let kit = Kit::new();
    let main = direct(vec![switched_off()]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = kit.start_sealed(&main, Some(&star));

    let result = runtime.login_begin(LoginTarget::Fresh).await;

    assert_eq!(result.err(), Some(ChatError::Disabled));
    assert_eq!(star.count(), 0);
}

#[tokio::test]
async fn a_missing_route_on_both_nodes_leaves_for_the_plain_flow() {
    let kit = Kit::new();
    let main = direct(vec![Reply::Missing]);
    let star = Origin::beside(&main, vec![Reply::Missing]);
    let runtime = kit.start_sealed(&main, Some(&star));

    let result = runtime.login_begin(LoginTarget::Fresh).await;

    assert_eq!(result.err(), Some(ChatError::Disabled));
    assert_eq!(star.count(), 1);
}

#[tokio::test]
async fn a_missing_route_on_main_alone_goes_on_to_star() {
    let kit = Kit::new();
    let main = direct(vec![Reply::Missing]);
    let star = Origin::beside(&main, vec![begun()]);
    let runtime = kit.start_sealed(&main, Some(&star));

    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    assert_eq!(star.count(), 1);
}

#[tokio::test]
async fn cancel_stops_the_solver() {
    let kit = Kit::new();
    let main = direct(vec![required(7, u32::MAX)]);
    let star = Origin::beside(&main, Vec::new());
    let runtime = Arc::new(kit.start_sealed(&main, Some(&star)));
    let mut status = runtime.status();

    let flow = tokio::spawn({
        let runtime = runtime.clone();
        async move { runtime.login_begin(LoginTarget::Fresh).await }
    });
    until(&mut status, "the solver starts", |now| now.checking).await;
    runtime.cancel_login();

    let result = flow.await.unwrap();
    assert_eq!(result.err(), Some(ChatError::NotReady));
    until(&mut status, "the solver ends", |now| !now.checking).await;
    assert_eq!(star.count(), 0);
}

#[tokio::test]
async fn a_cancel_with_nothing_running_does_not_touch_the_next_flow() {
    let kit = Kit::new();
    let main = direct(vec![required(7, 2), begun()]);
    let runtime = kit.start_sealed(&main, None);

    runtime.cancel_login();
    runtime.login_begin(LoginTarget::Fresh).await.unwrap();

    assert_eq!(main.count(), 2);
}
