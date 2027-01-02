use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::Tier;
use super::event::{Change, Event};
use super::plan::{Pro, plan_in};
use super::state::Inner;

#[test]
fn pro_failure_escalates_to_vpn_when_available_even_under_offline_window() {
    let mut inner = Inner::default();
    inner.pool.relays = vec!["r1".into()];
    inner.pool.pros = vec!["p1".into()];
    inner.vpn_available.store(true, Ordering::Release);

    let t0 = Instant::now();
    inner.conclude("api", Tier::Pro, t0);
    assert_eq!(inner.level("api", t0), Tier::Pro);

    inner.apply("api", Event::RelayFailed, t0 + Duration::from_secs(1));
    inner.apply("api", Event::ProFailed, t0 + Duration::from_secs(2));
    inner.apply("api", Event::ProFailed, t0 + Duration::from_secs(3));
    let ch = inner.apply("api", Event::ProFailed, t0 + Duration::from_secs(4));

    assert_eq!(ch, Change::EscalatedVpn);
    assert_eq!(inner.level("api", t0 + Duration::from_secs(4)), Tier::Vpn);
    assert!(inner.vpn_active.load(Ordering::Acquire));

    let hops = plan_in(&inner, "https://api.scnative.dev/me", Pro::Last, t0 + Duration::from_secs(4));
    assert_eq!(hops[0].tier, Tier::Vpn);
    assert_eq!(hops[0].url, "https://api.r1.relay.scnative.dev/me");

    let back = inner.apply("api", Event::RelayWon, t0 + Duration::from_secs(5));
    assert_eq!(back, Change::Unpinned);
    assert_eq!(inner.level("api", t0 + Duration::from_secs(5)), Tier::Relay);
    assert!(!inner.vpn_active.load(Ordering::Acquire));
}

#[test]
fn vpn_hop_is_strictly_last_resort_after_all_relays_and_pros() {
    let mut inner = Inner::default();
    inner.pool.relays = vec!["r1".into(), "r2".into()];
    inner.pool.pros = vec!["p1".into()];
    let now = Instant::now();

    let without_vpn = plan_in(&inner, "https://api.scnative.dev/me", Pro::Last, now);
    assert!(!without_vpn.iter().any(|h| h.tier == Tier::Vpn));

    inner.vpn_available.store(true, Ordering::Release);
    let with_vpn = plan_in(&inner, "https://api.scnative.dev/me", Pro::Last, now);
    let tiers: Vec<Tier> = with_vpn.iter().map(|h| h.tier).collect();
    assert_eq!(tiers, vec![Tier::Relay, Tier::Relay, Tier::Pro, Tier::Vpn]);
}
