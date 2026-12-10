use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_api::testing::{Reply, Server};
use sc_api::{ApiEvent, Call};
use serde_json::Value;

use common::{drain, rig, session};

#[tokio::test]
async fn a_401_reports_the_session_rejected_and_the_next_success_reports_it_works() {
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = asked.clone();
    let main = Server::start(move |_| match seen.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::json(401, r#"{"code":"session_expired"}"#),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));
    let mut events = rig.api.subscribe();

    let error = rig.api.call::<Value>(Call::get("/me")).await.unwrap_err();
    assert_eq!(error.status(), Some(401));
    assert_eq!(drain(&mut events), [ApiEvent::SessionRejected]);

    let _: Value = rig.api.call(Call::get("/me")).await.unwrap();
    assert_eq!(drain(&mut events), [ApiEvent::SessionWorks]);
    let _: Value = rig.api.call(Call::get("/me")).await.unwrap();
    assert!(drain(&mut events).is_empty());
}

#[tokio::test]
async fn a_star_403_does_not_hide_the_main_401() {
    let main = Server::start(|hit| match hit.path.as_str() {
        "/tracks" => Reply::json(401, r#"{"code":"session_expired"}"#),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let star = Server::start(|hit| match hit.path.as_str() {
        "/tracks" => Reply::json(403, r#"{"code":"not_premium"}"#),
        _ => Reply::json(500, "{}"),
    })
    .await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));
    let _: Value = rig.api.call(Call::get("/cool-star")).await.unwrap();
    let mut events = rig.api.subscribe();

    let error = rig
        .api
        .call::<Value>(Call::get("/tracks"))
        .await
        .unwrap_err();

    assert_eq!(error.status(), Some(401));
    assert_eq!(main.count("/tracks"), 1);
    assert_eq!(star.count("/tracks"), 1);
    assert_eq!(
        drain(&mut events),
        [ApiEvent::PremiumSuspect, ApiEvent::SessionRejected]
    );
}

#[tokio::test]
async fn three_rate_limits_make_one_burst_and_a_success_closes_it() {
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = asked.clone();
    let main = Server::start(move |_| match seen.fetch_add(1, Ordering::SeqCst) {
        0..4 => Reply::json(429, r#"{"error":"slow down"}"#).header("retry-after", "2"),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));
    let mut events = rig.api.subscribe();

    for round in 1..=4 {
        let error = rig.api.call::<Value>(Call::get("/me")).await.unwrap_err();
        assert!(error.rate_limited());
        assert_eq!(error.retry_after(), Some(2));
        let expected: &[ApiEvent] = if round == 3 {
            &[ApiEvent::RateLimited]
        } else {
            &[]
        };
        assert_eq!(drain(&mut events), expected);
    }

    let _: Value = rig.api.call(Call::get("/me")).await.unwrap();
    assert_eq!(drain(&mut events), [ApiEvent::SessionWorks]);
}

#[tokio::test]
async fn a_failed_write_is_reported_for_a_toast_but_a_failed_read_is_not() {
    let main = Server::start(|_| Reply::json(404, r#"{"code":"not_found"}"#)).await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));
    let mut events = rig.api.subscribe();

    let _ = rig.api.call::<Value>(Call::get("/tracks/1")).await;
    assert!(drain(&mut events).is_empty());
    let _ = rig
        .api
        .call::<Value>(Call::delete("/likes/1").quiet())
        .await;
    assert!(drain(&mut events).is_empty());

    let _ = rig.api.call::<Value>(Call::delete("/likes/1")).await;
    let refused = drain(&mut events);
    let [ApiEvent::Refused(refusal)] = refused.as_slice() else {
        panic!("expected one refusal");
    };
    assert_eq!(refusal.method, "DELETE");
    assert_eq!(refusal.path, "/likes/1");
    assert_eq!(refusal.status, 404);
    assert_eq!(refusal.code.as_deref(), Some("not_found"));
}

#[tokio::test]
async fn logging_out_forgets_the_open_trouble() {
    let asked = Arc::new(AtomicUsize::new(0));
    let seen = asked.clone();
    let main = Server::start(move |_| match seen.fetch_add(1, Ordering::SeqCst) {
        0 => Reply::json(401, "{}"),
        _ => Reply::json(200, "{}"),
    })
    .await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));
    let mut events = rig.api.subscribe();
    let _ = rig.api.call::<Value>(Call::get("/me")).await;
    assert_eq!(drain(&mut events), [ApiEvent::SessionRejected]);

    rig.api.set_session(None);
    rig.api.set_session(session(false));
    let _: Value = rig.api.call(Call::get("/me")).await.unwrap();

    assert!(drain(&mut events).is_empty());
}
