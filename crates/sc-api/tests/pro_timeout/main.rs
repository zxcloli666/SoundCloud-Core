#[path = "../common/mod.rs"]
mod common;
mod harness;

use std::time::Duration;

use sc_api::testing::{Reply, Server};
use sc_api::{Call, HostVerdict};
use serde_json::{Value, json};

use common::{rig_at, session};
use harness::{
    HoldingProxy, PRO, PRO_HOST, RELAY_HOST, SHORT, WAIT, expect_timeout, gated_server, jump,
    recv_target, routed_rig, settle, wait_hosts,
};

#[tokio::test]
async fn pro_level_host_gets_the_pro_timeout_budget() {
    let (proxy, mut seen) = HoldingProxy::start(true).await;
    let rig = routed_rig(&proxy, &Server::closed().await);
    rig.net.edge().escalate_all("test");
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let task = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });

    assert_eq!(recv_target(&mut seen).await, PRO_HOST);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(9)).await;
    settle().await;
    assert!(!task.is_finished());

    tokio::time::advance(Duration::from_secs(2)).await;
    tokio::time::resume();
    assert_eq!(recv_target(&mut seen).await, RELAY_HOST);

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(8)).await;
    settle().await;
    assert!(!task.is_finished());

    tokio::time::advance(Duration::from_secs(2)).await;
    tokio::time::resume();
    expect_timeout(task).await;
}

#[tokio::test]
async fn direct_reachable_host_keeps_the_short_timeout() {
    let (main, mut arrived) = gated_server().await;
    let rig = rig_at(&main, &main, &Server::closed().await);
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let timed_out = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });
    let first = tokio::time::timeout(WAIT, arrived.recv())
        .await
        .unwrap()
        .unwrap();
    jump(9).await;
    expect_timeout(timed_out).await;
    drop(first);

    let api = rig.api.clone();
    let answered = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });
    let second = tokio::time::timeout(WAIT, arrived.recv())
        .await
        .unwrap()
        .unwrap();
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(5)).await;
    let _ = second.send(());
    tokio::time::resume();
    let body = tokio::time::timeout(WAIT, answered)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(body, json!({ "ok": true }));
}

#[tokio::test]
async fn relay_level_host_keeps_the_short_timeout() {
    let (proxy, mut seen) = HoldingProxy::start(true).await;
    let rig = routed_rig(&proxy, &Server::closed().await);
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let task = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });

    assert_eq!(recv_target(&mut seen).await, RELAY_HOST);
    jump(6).await;
    assert_eq!(recv_target(&mut seen).await, PRO_HOST);
    jump(3).await;
    expect_timeout(task).await;
}

#[tokio::test]
async fn without_pro_timeout_a_pro_host_keeps_the_short_timeout() {
    let (proxy, mut seen) = HoldingProxy::start(true).await;
    let rig = routed_rig(&proxy, &Server::closed().await);
    rig.net.edge().escalate_all("test");
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let task = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT))
            .await
    });

    assert_eq!(recv_target(&mut seen).await, PRO_HOST);
    jump(6).await;
    assert_eq!(recv_target(&mut seen).await, RELAY_HOST);
    jump(3).await;
    expect_timeout(task).await;
}

#[tokio::test]
async fn a_down_pro_host_keeps_the_down_host_cap() {
    let status = Server::start(|hit| match hit.path.as_str() {
        "/beacon" => Reply::json(204, ""),
        _ => Reply::json(200, r#"{"roles":{"main":"operational"}}"#),
    })
    .await;
    let (proxy, mut seen) = HoldingProxy::start(false).await;
    let rig = routed_rig(&proxy, &status.base);
    rig.api.request_probe(true);
    let hosts = wait_hosts(&rig.api, |hosts| {
        hosts.main == HostVerdict::Down && !hosts.probing
    })
    .await;
    assert_eq!(hosts.main, HostVerdict::Down);

    proxy.set_hold(true);
    while seen.try_recv().is_ok() {}
    rig.net.edge().escalate_all("test");
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let task = tokio::spawn(async move {
        api.call::<Value>(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });

    assert_eq!(recv_target(&mut seen).await, PRO_HOST);
    jump(7).await;
    assert_eq!(recv_target(&mut seen).await, RELAY_HOST);
    jump(4).await;
    expect_timeout(task).await;
}

#[tokio::test]
async fn stream_uses_pro_timeout_on_pro_and_short_timeout_otherwise() {
    let (proxy, mut seen) = HoldingProxy::start(true).await;
    let rig = routed_rig(&proxy, &Server::closed().await);
    rig.net
        .edge()
        .set_pool(vec!["r1".to_string(), "r2".to_string()], Vec::new());
    rig.net.edge().escalate_all("test");
    rig.api.set_session(session(false));

    let api = rig.api.clone();
    let pro_stream = tokio::spawn(async move {
        api.stream(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });

    assert_eq!(recv_target(&mut seen).await, PRO_HOST);
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(9)).await;
    settle().await;
    assert!(!pro_stream.is_finished());

    tokio::time::advance(Duration::from_secs(2)).await;
    tokio::time::resume();
    assert_eq!(recv_target(&mut seen).await, RELAY_HOST);

    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(7)).await;
    settle().await;
    assert!(!pro_stream.is_finished());

    tokio::time::advance(Duration::from_secs(3)).await;
    tokio::time::resume();
    expect_timeout(pro_stream).await;

    let (plain_proxy, mut plain_seen) = HoldingProxy::start(true).await;
    let plain_rig = routed_rig(&plain_proxy, &Server::closed().await);
    plain_rig.api.set_session(session(false));

    let api = plain_rig.api.clone();
    let relay_stream = tokio::spawn(async move {
        api.stream(Call::post("/voice/chat").timeout(SHORT).pro_timeout(PRO))
            .await
    });

    assert_eq!(recv_target(&mut plain_seen).await, RELAY_HOST);
    jump(9).await;
    expect_timeout(relay_stream).await;
}
