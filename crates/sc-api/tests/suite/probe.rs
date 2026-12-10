use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use sc_api::testing::{Reply, Server};
use sc_api::{ApiEvent, Call, Failover, HostVerdict, NetVerdict};
use sc_net::NetEvent;
use serde_json::Value;

use common::{drain, rig, rig_at, session, until};

#[tokio::test]
async fn a_probe_that_reaches_main_marks_it_up() {
    let main = Server::start(|_| Reply::json(200, r#"{"status":"ok"}"#)).await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;

    rig.api.request_probe(true);
    let hosts = until(&rig.api, |hosts| {
        hosts.main == HostVerdict::Up && !hosts.probing
    })
    .await;

    assert_eq!(hosts.net, NetVerdict::Online);
    assert_eq!(hosts.incident, 0);
    assert_eq!(main.count("/health"), 1);
    assert_eq!(star.count("/health"), 0);
}

#[tokio::test]
async fn main_down_with_star_alive_opens_an_incident_and_star_takes_premium() {
    let healthy = Arc::new(AtomicBool::new(false));
    let back = healthy.clone();
    let main = Server::start(move |_| {
        if back.load(Ordering::SeqCst) {
            Reply::json(200, "{}")
        } else {
            Reply::json(503, r#"{"error":"down"}"#)
        }
    })
    .await;
    let star = Server::start(|_| Reply::json(200, "{}")).await;
    let rig = rig(&main, &star).await;
    rig.api.set_session(session(true));
    let mut events = rig.api.subscribe();
    let mut net_events = rig.net.subscribe();

    rig.api.request_probe(true);
    let hosts = until(&rig.api, |hosts| {
        hosts.main == HostVerdict::Down && !hosts.probing
    })
    .await;

    assert_eq!(hosts.star, HostVerdict::Up);
    assert_eq!(hosts.incident, 1);
    assert_eq!(hosts.failover, Failover::StarActive);
    assert!(!hosts.route_blocked);
    assert_eq!(main.count("/health"), 2);
    assert!(drain(&mut events).contains(&ApiEvent::PremiumSuspect));
    let reasons: Vec<String> = std::iter::from_fn(|| net_events.try_recv().ok())
        .filter_map(|event| match event {
            NetEvent::AutoCheckRequested { reason } => Some(reason),
            _ => None,
        })
        .collect();
    assert_eq!(reasons, ["main-down"]);

    healthy.store(true, Ordering::SeqCst);
    rig.api.set_session(None);
    let _: Value = rig.api.call(Call::get("/tracks")).await.unwrap();

    assert_eq!(rig.api.hosts().borrow().main, HostVerdict::Up);
    assert!(drain(&mut events).contains(&ApiEvent::MainBack));
}

#[tokio::test]
async fn nothing_answering_and_no_beacon_means_no_internet() {
    let main = Server::closed().await;
    let star = Server::closed().await;
    let status = Server::closed().await;
    let rig = rig_at(&main, &star, &status);

    rig.api.request_probe(true);
    let hosts = until(&rig.api, |hosts| hosts.net == NetVerdict::NoInternet).await;

    assert_eq!(hosts.main, HostVerdict::Unknown);
    assert_eq!(hosts.failover, Failover::None);
    assert_eq!(hosts.incident, 0);
}

#[tokio::test]
async fn a_blocked_route_with_internet_asks_the_status_page() {
    let main = Server::closed().await;
    let star = Server::closed().await;
    let status = Server::start(|hit| match hit.path.as_str() {
        "/beacon" => Reply::json(204, ""),
        _ => Reply::json(200, r#"{"roles":{"main":"operational"}}"#),
    })
    .await;
    let rig = rig_at(&main, &star, &status.base);

    rig.api.request_probe(true);
    let hosts = until(&rig.api, |hosts| {
        hosts.main == HostVerdict::Down && !hosts.probing
    })
    .await;

    assert!(hosts.route_blocked);
    assert_eq!(hosts.net, NetVerdict::Online);
    assert_eq!(hosts.remote, HostVerdict::Up);
    assert_eq!(hosts.star, HostVerdict::Down);
    assert_eq!(hosts.failover, Failover::AllDown);
    assert_eq!(status.count("/verdict"), 1);
}
