use crate::common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use common::{Seen, Server, config, rig, until};
use sc_scrobble::{ScrobbleStatus, Timing};
use serde_json::{Value, json};

const USER: &str = r##"{"user":{"name":"loli","url":"https://last.fm/user/loli","playcount":"5","registered":{"unixtime":"100"},"image":[{"#text":"s.png"},{"#text":"l.png"}]}}"##;

fn lastfm(
    pending_for: usize,
    ended_with: &'static str,
) -> (Arc<AtomicUsize>, impl Fn(&Seen) -> (u16, String)) {
    let sessions = Arc::new(AtomicUsize::new(0));
    let counter = sessions.clone();
    let handler = move |seen: &Seen| match seen.form("method").as_deref() {
        Some("auth.getToken") => (200, r#"{"token":"tok en"}"#.to_owned()),
        Some("auth.getSession") => {
            if counter.fetch_add(1, Ordering::SeqCst) < pending_for {
                (200, r#"{"error":14,"message":"not authorized"}"#.to_owned())
            } else {
                (200, ended_with.to_owned())
            }
        }
        Some("user.getInfo") => (200, USER.to_owned()),
        _ => (200, "{}".to_owned()),
    };
    (sessions, handler)
}

const SESSION: &str = r#"{"session":{"name":"loli","key":"sk"}}"#;
const EXPIRED: &str = r#"{"error":15,"message":"token expired"}"#;

fn idle_server() -> impl Fn(&Seen) -> (u16, String) {
    |_| (200, "{}".to_owned())
}

fn phase(status: &ScrobbleStatus) -> Value {
    serde_json::to_value(&status.lastfm_auth).unwrap()
}

#[tokio::test]
async fn the_poll_connects_once_the_user_confirms() {
    let (sessions, handler) = lastfm(3, SESSION);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler.lastfm_auth_start().await.unwrap();

    let urls = rig.opened.urls.lock().unwrap().clone();
    assert_eq!(urls.len(), 1);
    assert!(urls[0].starts_with(&format!("{}/auth/?api_key=key&token=tok", fm.base)));
    assert!(urls[0].ends_with("tok+en"), "{}", urls[0]);
    assert_eq!(
        phase(&rig.scrobbler.status()),
        json!({ "phase": "waiting" })
    );

    until("lastfm connected", || {
        rig.scrobbler.status().lastfm.profile.is_some()
    })
    .await;
    let status = rig.scrobbler.status();
    let profile = status.lastfm.profile.unwrap();
    assert_eq!(profile.name, "loli");
    assert_eq!(profile.image.as_deref(), Some("l.png"));
    assert_eq!(profile.playcount, Some(5));
    assert_eq!(profile.since, Some(100));
    assert_eq!(phase(&rig.scrobbler.status()), json!({ "phase": "idle" }));
    assert_eq!(sessions.load(Ordering::SeqCst), 4);

    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(sessions.load(Ordering::SeqCst), 4, "the poll stopped");
}

#[tokio::test]
async fn an_expired_token_ends_the_flow_with_a_failure() {
    let (_, handler) = lastfm(1, EXPIRED);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    until("failed phase", || {
        phase(&rig.scrobbler.status()) == json!({ "phase": "error", "failure": "failed" })
    })
    .await;
    assert!(rig.scrobbler.status().lastfm.profile.is_none());
    let error = rig.scrobbler.lastfm_auth_check().await.unwrap_err();
    assert_eq!(error.code, "expired");
}

#[tokio::test]
async fn cancel_stops_the_poll() {
    let (sessions, handler) = lastfm(usize::MAX, SESSION);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let rig = rig(config(&fm, &lb));
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    until("first poll", || sessions.load(Ordering::SeqCst) > 0).await;
    rig.scrobbler.lastfm_auth_cancel();
    assert_eq!(phase(&rig.scrobbler.status()), json!({ "phase": "idle" }));
    tokio::time::sleep(Duration::from_millis(80)).await;
    let after_cancel = sessions.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(150)).await;
    assert_eq!(sessions.load(Ordering::SeqCst), after_cancel);
    assert!(rig.scrobbler.status().lastfm.profile.is_none());
}

#[tokio::test]
async fn a_flow_nobody_confirms_times_out() {
    let (_, handler) = lastfm(usize::MAX, SESSION);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let mut cfg = config(&fm, &lb);
    cfg.timing = Timing {
        auth_timeout: Duration::from_millis(120),
        ..cfg.timing
    };
    let rig = rig(cfg);
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    until("timeout", || {
        phase(&rig.scrobbler.status()) == json!({ "phase": "error", "failure": "timeout" })
    })
    .await;
}

#[tokio::test]
async fn a_closed_browser_leaves_the_url_to_the_user() {
    let (_, handler) = lastfm(usize::MAX, SESSION);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let rig = rig(config(&fm, &lb));
    *rig.opened.fail.lock().unwrap() = true;
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    let phase = phase(&rig.scrobbler.status());
    assert_eq!(phase["phase"], "manual");
    assert!(phase["url"].as_str().unwrap().contains("token=tok"));
}

#[tokio::test]
async fn start_failures_say_network_or_refused() {
    let fm = Server::start(|_| (500, "boom".to_owned())).await;
    let lb = Server::start(idle_server()).await;
    let rig = rig(config(&fm, &lb));
    let error = rig.scrobbler.lastfm_auth_start().await.unwrap_err();
    assert_eq!(error.code, "network");
    assert_eq!(
        phase(&rig.scrobbler.status()),
        json!({ "phase": "error", "failure": "network" })
    );

    let fm = Server::start(|_| (200, r#"{"error":10,"message":"bad key"}"#.to_owned())).await;
    let rig = common::rig(config(&fm, &lb));
    let error = rig.scrobbler.lastfm_auth_start().await.unwrap_err();
    assert_eq!(error.code, "refused");
}

#[tokio::test]
async fn without_built_in_keys_the_flow_is_unavailable() {
    let fm = Server::start(idle_server()).await;
    let lb = Server::start(idle_server()).await;
    let mut cfg = config(&fm, &lb);
    cfg.lastfm = None;
    let rig = rig(cfg);
    assert!(!rig.scrobbler.status().lastfm.available);
    assert!(rig.scrobbler.status().listenbrainz.available);
    let error = rig.scrobbler.lastfm_auth_start().await.unwrap_err();
    assert_eq!(error.code, "unavailable");
}

#[tokio::test]
async fn the_finish_method_checks_at_once() {
    let (_, handler) = lastfm(0, SESSION);
    let fm = Server::start(handler).await;
    let lb = Server::start(idle_server()).await;
    let mut cfg = config(&fm, &lb);
    cfg.timing.auth_poll = Duration::from_secs(3600);
    let rig = rig(cfg);
    rig.scrobbler.lastfm_auth_start().await.unwrap();
    let status: Option<ScrobbleStatus> = serde_json::from_value(
        rig.app
            .dispatch("scrobble.lastfm_auth_finish", Value::Null)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(status.unwrap().lastfm.profile.unwrap().name, "loli");
}
