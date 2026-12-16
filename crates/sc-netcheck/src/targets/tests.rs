use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use sc_net::Edge;
use sc_net::dns::doh;
use sc_net::fail::{Fail, FailKind, Phase};
use sc_net::wreq;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::probe::{
    APP_RETRY_FLOOR, APP_TIMEOUT, SYSTEM_DNS_BUDGET, TARGET_CAP, app_probe, reached, retried, total,
};
use super::{PRO_TARGETS, RELAY_TARGETS, Target, internet_seen, listed, targets};
use crate::model::{AppProbe, DnsAnswer, DohProbe, PhaseProbe, TargetId, Tone};
use crate::phases::Budget;
use crate::status::EXTERNAL_TIMEOUT;
use crate::verdict;

const SLOW_RTT: Duration = Duration::from_secs(2);

fn main_target() -> Target {
    Target {
        id: TargetId::Relay,
        node: Some("r1".to_string()),
        host: "r1.relay.scnative.dev".to_string(),
    }
}

#[test]
fn a_doh_answer_proves_the_internet_works() {
    let mut check = main_target().pending();
    assert!(!internet_seen(std::slice::from_ref(&check), &[]));
    check.doh = Some(DnsAnswer {
        addrs: vec!["188.165.221.195".parse().unwrap()],
        ..DnsAnswer::default()
    });
    assert!(internet_seen(std::slice::from_ref(&check), &[]));
    let provider = DohProbe {
        provider: "google".to_string(),
        ok: true,
        ms: Some(4_000),
        fail: None,
    };
    assert!(internet_seen(&[main_target().pending()], &[provider]));
}

#[test]
fn a_slow_link_fits_every_budget() {
    assert!(SYSTEM_DNS_BUDGET >= SLOW_RTT * 3);
    assert!(EXTERNAL_TIMEOUT >= SLOW_RTT * 4);
    assert!(APP_TIMEOUT >= SLOW_RTT * 5);
    let budget = Budget::default();
    let probe = budget.tcp + budget.tls + budget.first_byte;
    let lookups = SYSTEM_DNS_BUDGET.max(doh::TOTAL_BUDGET);
    assert!(TARGET_CAP >= lookups + probe.max(APP_TIMEOUT));
}

#[test]
fn the_check_lists_only_what_the_app_contacts() {
    let edge = Edge::default();
    let list = targets(&edge, false);
    let ids: Vec<TargetId> = list.iter().map(|target| target.id).collect();
    assert_eq!(ids.first(), Some(&TargetId::Relay));
    assert!(!ids.contains(&TargetId::Call));
    let relay = &list[0];
    let node = relay.node.as_deref().unwrap();
    assert_eq!(relay.host, format!("{node}.relay.scnative.dev"));
    let pro = list
        .iter()
        .find(|target| target.id == TargetId::Pro)
        .unwrap();
    assert_eq!(pro.node.as_deref(), Some("p1"));
    assert_eq!(pro.host, "p1.pro.scnative.dev");
    let images = list
        .iter()
        .find(|target| target.id == TargetId::Images)
        .unwrap();
    assert_eq!(images.host, "images.scnative.dev");
    let last = list.last().unwrap();
    assert_eq!(last.id, TargetId::SoundCloud);
    assert_eq!(last.host, "api-v2.soundcloud.com");
    assert!(!last.ours());
    assert_eq!(last.path(), "/");
    assert!(list.iter().filter(|target| target.ours()).all(|target| {
        [
            "relay.scnative.dev",
            "pro.scnative.dev",
            "images.scnative.dev",
        ]
        .iter()
        .any(|zone| target.host.ends_with(zone))
    }));
    assert!(list.len() <= RELAY_TARGETS + PRO_TARGETS + 2);
}

#[test]
fn a_drained_call_node_is_not_checked() {
    let pool = vec![("call-1".to_string(), 1.0), ("call-9".to_string(), 0.0)];
    let calls: Vec<String> = listed(vec!["r1".to_string()], Vec::new(), pool)
        .into_iter()
        .filter(|target| target.id == TargetId::Call)
        .map(|target| target.host)
        .collect();
    assert_eq!(calls, ["call-1.scnative.dev"]);
}

#[test]
fn a_pending_target_shows_pending_cells() {
    let target = main_target();
    assert_eq!(target.pending().cells, [Tone::Pending; 4]);
    assert_eq!(verdict::cells(&target.pending())[0], Tone::Skip);
}

#[test]
fn the_total_adds_up_a_passed_probe_or_falls_back_to_the_app() {
    let probe = PhaseProbe {
        dns_ms: Some(5),
        tcp_ms: Some(30),
        tls_ms: Some(40),
        first_byte_ms: Some(50),
        status: Some(200),
        ..PhaseProbe::default()
    };
    assert_eq!(total(Some(&probe), None), Some(125));
    let app = AppProbe {
        ok: true,
        status: Some(200),
        ms: Some(90),
        fail: None,
    };
    let failed = PhaseProbe {
        status: None,
        ..probe
    };
    assert_eq!(total(Some(&failed), Some(&app)), Some(90));
    assert_eq!(total(None, None), None);
}

async fn silent_first_time() -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let accepted = Arc::new(AtomicUsize::new(0));
    let counter = accepted.clone();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let first = counter.fetch_add(1, Ordering::SeqCst) == 0;
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = socket.read(&mut buf).await;
                if first {
                    tokio::time::sleep(Duration::from_secs(30)).await;
                    return;
                }
                let _ = socket
                    .write_all(b"HTTP/1.1 200 OK\r\ncontent-length: 2\r\n\r\nok")
                    .await;
                tokio::time::sleep(Duration::from_secs(1)).await;
            });
        }
    });
    (format!("http://{addr}/health"), accepted)
}

#[tokio::test]
async fn an_app_path_that_only_timed_out_is_tried_once_more_when_the_probe_passed() {
    let (url, accepted) = silent_first_time().await;
    let client = wreq::Client::builder().no_proxy().build().unwrap();
    let first = app_probe(&client, &url, Duration::from_millis(300)).await;
    assert!(!first.ok);
    assert_eq!(
        first.fail.as_ref().map(|fail| fail.kind),
        Some(FailKind::Timeout)
    );
    let room = APP_RETRY_FLOOR * 2;

    let probe_failed = retried(Some(&client), &url, Some(first.clone()), false, room).await;
    assert_eq!(probe_failed.as_ref(), Some(&first));
    let no_room = APP_RETRY_FLOOR / 2;
    let late = retried(Some(&client), &url, Some(first.clone()), true, no_room).await;
    assert_eq!(late.as_ref(), Some(&first));
    assert_eq!(accepted.load(Ordering::SeqCst), 1);

    let again = retried(Some(&client), &url, Some(first), true, room)
        .await
        .unwrap();
    assert!(again.ok, "{again:?}");
    assert_eq!(again.status, Some(200));
    assert_eq!(accepted.load(Ordering::SeqCst), 2);
}

#[test]
fn a_probe_that_got_through_the_handshake_reached_the_server() {
    let failed = |kind: FailKind, phase: Phase| PhaseProbe {
        tcp_ms: Some(1_000),
        fail: Some(Fail {
            phase: Some(phase),
            ..Fail::of(kind)
        }),
        ..PhaseProbe::default()
    };
    let passed = PhaseProbe {
        status: Some(200),
        ..PhaseProbe::default()
    };
    assert!(reached(&passed));
    assert!(reached(&failed(FailKind::Timeout, Phase::FirstByte)));
    assert!(!reached(&failed(FailKind::Timeout, Phase::Tcp)));
    assert!(!reached(&failed(FailKind::Timeout, Phase::Tls)));
    assert!(!reached(&failed(FailKind::Reset, Phase::FirstByte)));
    assert!(!reached(&PhaseProbe::default()));
}

#[tokio::test]
async fn a_refused_app_path_is_not_tried_again() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/health", listener.local_addr().unwrap());
    drop(listener);
    let client = wreq::Client::builder().no_proxy().build().unwrap();
    let first = app_probe(&client, &url, APP_TIMEOUT).await;
    assert_eq!(
        first.fail.as_ref().map(|fail| fail.kind),
        Some(FailKind::Refused)
    );
    let kept = retried(Some(&client), &url, Some(first.clone()), true, APP_TIMEOUT).await;
    assert_eq!(kept, Some(first));
}
