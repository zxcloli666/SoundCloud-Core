use std::time::Duration;

use futures_util::future::{self, FutureExt};
use sc_diag::diag::Service;
use sc_net::attempt::{Attempt, AttemptRing, Role};
use sc_net::edge::Tier;
use sc_net::fail::FailKind;

use crate::fixture::sample;
use crate::model::{Hint, NetReport, Trigger, Verdict};
use crate::{Memory, STALE_MS, auto_due, auto_gap, is_stale, reason_of, shown_verdict};

const MINUTE_MS: u64 = 60_000;

fn auto(verdict: Verdict) -> NetReport {
    NetReport {
        trigger: Trigger::Auto,
        verdict,
        hint: Hint::Zapret,
        ..sample(0)
    }
}

#[test]
fn auto_runs_back_off_while_the_verdict_stays_the_same() {
    let minutes = |reports: &[NetReport]| auto_gap(reports).as_secs() / 60;
    assert_eq!(minutes(&[]), 10);
    let same = auto(Verdict::RelayOnly);
    assert_eq!(minutes(std::slice::from_ref(&same)), 10);
    assert_eq!(minutes(&[same.clone(), same.clone()]), 20);
    assert_eq!(minutes(&[same.clone(), same.clone(), same.clone()]), 40);
    assert_eq!(minutes(&vec![same.clone(); 5]), 60);
    let changed = [auto(Verdict::Reset), same.clone(), same.clone()];
    assert_eq!(minutes(&changed), 10);
    let manual = [same.clone(), sample(0), same.clone()];
    assert_eq!(minutes(&manual), 10);
    let rehinted = NetReport {
        hint: Hint::None,
        ..same.clone()
    };
    assert_eq!(minutes(&[same, rehinted]), 10);
    assert!(auto_gap(&vec![auto(Verdict::Offline); 5]) <= Duration::from_secs(3600));
}

#[test]
fn an_automatic_check_waits_for_the_gap_and_never_overlaps() {
    let now = 100 * MINUTE_MS;
    assert!(auto_due(&Memory::default(), now));
    let finished = |ago: u64, reports: Vec<NetReport>| Memory {
        reports,
        finished_ms: Some(now - ago * MINUTE_MS),
        ..Memory::default()
    };
    assert!(!auto_due(&finished(5, Vec::new()), now));
    assert!(auto_due(&finished(10, Vec::new()), now));
    let streak = vec![auto(Verdict::Reset); 2];
    assert!(!auto_due(&finished(15, streak.clone()), now));
    assert!(auto_due(&finished(20, streak), now));
    let running = Memory {
        flight: Some(future::pending().boxed().shared()),
        ..Memory::default()
    };
    assert!(!auto_due(&running, now));
}

#[test]
fn a_reason_from_the_frontend_is_short_and_plain() {
    assert_eq!(reason_of("main-down"), "main-down");
    assert_eq!(reason_of("x?session_id=1&y"), "xsessionid1y");
    assert_eq!(reason_of(&"a".repeat(100)).len(), 32);
}

#[test]
fn the_net_check_reads_the_attempt_ring() {
    let ring = AttemptRing::new();
    let origin = "paths-view.scnative.dev";
    let make = |origin: &str, status: u16, fail: Option<FailKind>| Attempt {
        at_ms: 1,
        trace: "t".repeat(32),
        span: "s".repeat(16),
        debug: false,
        service: Service::Api,
        method: "GET".to_string(),
        path: "/".to_string(),
        hop: "direct".to_string(),
        origin: origin.to_string(),
        tier: Tier::Relay,
        role: Role::Hedge,
        source: "audio",
        status,
        ms: 12,
        error: None,
        fail,
        bytes: 0,
    };
    ring.record(make(origin, 0, Some(FailKind::Reset)));
    ring.record(make(origin, 502, None));
    ring.record(make("", 200, None));
    let mine: Vec<_> = ring
        .recent_paths(300)
        .into_iter()
        .filter(|event| event.origin == origin)
        .collect();
    assert_eq!(mine.len(), 2);
    assert_eq!(mine[0].status, Some(502));
    assert!(!mine[0].ok);
    assert_eq!(mine[1].fail, Some(FailKind::Reset));
    assert_eq!(mine[1].status, None);
    assert_eq!(mine[1].ms, Some(12));
    assert_eq!(mine[1].role, Role::Hedge);
    assert!(
        ring.recent_paths(300)
            .iter()
            .all(|event| !event.origin.is_empty())
    );
}

#[test]
fn stale_and_shown_verdict_match_old_frontend_rules() {
    let report = sample(10_000);
    assert!(is_stale(None, 10_000));
    assert!(!is_stale(Some(&report), 10_000 + STALE_MS));
    assert!(is_stale(Some(&report), 10_000 + STALE_MS + 1));

    assert_eq!(shown_verdict(Some(&report), true, false), Verdict::Checking);
    assert_eq!(shown_verdict(Some(&report), false, false), Verdict::Ok);
    let checking = NetReport {
        verdict: Verdict::Checking,
        ..report
    };
    assert_eq!(
        shown_verdict(Some(&checking), false, true),
        Verdict::Unknown
    );
    assert_eq!(shown_verdict(None, false, false), Verdict::Checking);
    assert_eq!(shown_verdict(None, false, true), Verdict::Unknown);
}
