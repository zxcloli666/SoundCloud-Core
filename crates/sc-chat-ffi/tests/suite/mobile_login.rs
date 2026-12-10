use crate::fake;
use crate::support;

use fake::{Origin, REQUEST, Reply, World, begun, required};
use sc_chat::sc_chat_wire::pow::{POW_V, verify};
use sc_chat::{ChatError, LoginTarget};
use support::settle;

#[tokio::test]
async fn the_first_try_carries_only_the_capability_marker() {
    let world = World::new(vec![begun()]);
    let phone = world.phone();

    let opened = settle(phone.client.login_begin(LoginTarget::Fresh))
        .await
        .unwrap();

    assert_eq!(opened.login_request_id.to_string(), REQUEST);
    world.origin.seen(|seen| {
        assert_eq!(seen.len(), 1);
        let marker = seen[0].pow.as_ref().unwrap();
        assert_eq!(marker.v, POW_V);
        assert!(marker.solution.is_empty() && marker.seed.is_empty() && marker.effort == 0);
    });
}

#[tokio::test]
async fn a_login_solves_the_pow_it_is_asked_for_and_sends_the_answer_again() {
    let world = World::new(vec![required(7, 2), begun()]);
    let phone = world.phone();

    let opened = settle(phone.client.login_begin(LoginTarget::Fresh))
        .await
        .unwrap();

    assert_eq!(opened.login_request_id.to_string(), REQUEST);
    world.origin.seen(|seen| {
        assert_eq!(seen.len(), 2);
        let proof = seen[1].pow.clone().unwrap();
        let bind = seen[1].bind.as_ref().unwrap();
        assert_eq!((proof.seed.clone(), proof.effort), (vec![7; 32], 2));
        assert_eq!(verify(&proof, &bind.auth_pub, "/auth/login"), Ok(()));
    });
}

#[tokio::test]
async fn a_dead_origin_leaves_the_login_offline() {
    let world = World::new(vec![Reply::Down]);
    let phone = world.phone();

    let refused = settle(phone.client.login_begin(LoginTarget::Fresh)).await;

    assert_eq!(refused.err(), Some(ChatError::Offline));
}

#[tokio::test]
async fn a_dead_main_origin_fails_over_to_star() {
    let world = World::new(vec![Reply::Down]);
    let star = Origin::beside(&world.origin, vec![begun()]);
    let phone = world.phone_with("0.0.0", Some(star.clone()));

    let opened = settle(phone.client.login_begin(LoginTarget::Fresh))
        .await
        .unwrap();

    assert_eq!(opened.login_request_id.to_string(), REQUEST);
    world.origin.seen(|seen| assert_eq!(seen.len(), 1));
    star.seen(|seen| assert_eq!(seen.len(), 1));
}

#[tokio::test]
async fn without_a_star_transport_a_dead_origin_stays_offline() {
    let world = World::new(vec![Reply::Down]);
    let phone = world.phone();

    let refused = settle(phone.client.login_begin(LoginTarget::Fresh)).await;

    assert_eq!(refused.err(), Some(ChatError::Offline));
}
