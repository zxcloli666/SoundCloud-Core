use crate::common;

use sc_api::testing::{Reply, Server};
use sc_api::{ApiError, Call, REFRESH_PATH};
use serde_json::{Value, json};

use common::{rig, session};

fn ok() -> Reply {
    Reply::json(200, r#"{"ok":true}"#)
}

#[tokio::test]
async fn free_users_ask_main_only_and_carry_the_token() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| ok()).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));

    let answer: Value = rig
        .api
        .call(Call::get("/tracks").query("limit", 5))
        .await
        .unwrap();

    assert_eq!(answer, json!({ "ok": true }));
    assert_eq!(main.count("/tracks"), 1);
    assert!(star.hits().is_empty());
    let hit = &main.hits()[0];
    assert_eq!(hit.path, "/tracks?limit=5");
    assert_eq!(hit.header("x-session-id"), Some("free-token"));
}

#[tokio::test]
async fn premium_asks_star_first_and_a_failing_star_cools_down() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| Reply::json(500, r#"{"error":"boom"}"#)).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));

    let first: Value = rig.api.call(Call::get("/tracks")).await.unwrap();
    let second: Value = rig.api.call(Call::get("/tracks")).await.unwrap();

    assert_eq!(first, json!({ "ok": true }));
    assert_eq!(second, first);
    assert_eq!(star.count("/tracks"), 1);
    assert_eq!(main.count("/tracks"), 2);
    assert_eq!(star.hits()[0].header("x-session-id"), Some("star-token"));
}

#[tokio::test]
async fn a_mutation_is_not_replayed_after_an_application_error() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| Reply::json(502, r#"{"error":"upstream"}"#)).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));

    let error = rig
        .api
        .call::<Value>(Call::post("/likes/1").json(&json!({ "id": 1 })))
        .await
        .unwrap_err();

    assert_eq!(error.status(), Some(502));
    assert_eq!(main.count("/likes/1"), 0);
    let hit = &star.hits()[0];
    assert_eq!(hit.method, "POST");
    assert_eq!(hit.body, r#"{"id":1}"#);
    assert_eq!(hit.header("content-type"), Some("application/json"));
}

#[tokio::test]
async fn a_mutation_is_replayed_after_an_infrastructure_page() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| Reply::html(502, "<html>Bad Gateway</html>")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));

    let answer: Value = rig.api.call(Call::post("/likes/1")).await.unwrap();

    assert_eq!(answer, json!({ "ok": true }));
    assert_eq!(star.count("/likes/1"), 1);
    assert_eq!(main.count("/likes/1"), 1);
}

#[tokio::test]
async fn main_refusing_a_session_star_accepts_moves_premium_control_to_star() {
    let main = Server::start(|hit| match hit.path.as_str() {
        REFRESH_PATH => Reply::json(401, r#"{"code":"session_expired"}"#),
        _ => ok(),
    })
    .await;
    let star = Server::start(|_| ok()).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));

    let renewed: Value = rig.api.call(Call::post(REFRESH_PATH)).await.unwrap();

    assert_eq!(renewed, json!({ "ok": true }));
    assert!(rig.api.hosts().borrow().main_degraded);
    let _: Value = rig.api.call(Call::get("/auth/check")).await.unwrap();
    assert_eq!(star.count("/auth/check"), 1);
    assert_eq!(main.count("/auth/check"), 0);
}

#[tokio::test]
async fn bad_main_answers_degrade_main_for_premium() {
    let main = Server::start(|hit| match hit.path.as_str() {
        "/tracks" => Reply::json(500, r#"{"error":"slow db"}"#),
        _ => ok(),
    })
    .await;
    let star = Server::start(|_| ok()).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));

    for _ in 0..3 {
        let error = rig
            .api
            .call::<Value>(Call::get("/tracks"))
            .await
            .unwrap_err();
        assert_eq!(error.status(), Some(500));
    }

    assert!(rig.api.hosts().borrow().main_degraded);
    rig.api.set_session(session(true));
    let _: Value = rig.api.call(Call::get("/auth/check")).await.unwrap();
    assert_eq!(star.count("/auth/check"), 1);
    assert_eq!(main.count("/auth/check"), 0);
}

#[tokio::test]
async fn an_unreachable_main_is_a_net_error() {
    let main = Server::closed().await;
    let star = Server::start(|_| ok()).await;
    let rig = common::rig_at(&main, &star.base, &Server::closed().await);
    rig.api.set_session(session(false));

    let error = rig
        .api
        .call::<Value>(Call::get("/tracks"))
        .await
        .unwrap_err();

    assert!(matches!(error, ApiError::Net { .. }));
    assert!(star.hits().is_empty());
}

#[tokio::test]
async fn the_preferred_base_follows_the_session() {
    let main = Server::start(|_| ok()).await;
    let star = Server::start(|_| ok()).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(false));
    assert_eq!(rig.api.base_for("/tracks/upload"), main.base);
    rig.api.set_session(session(true));
    assert_eq!(rig.api.base_for("/tracks/upload"), star.base);
}
