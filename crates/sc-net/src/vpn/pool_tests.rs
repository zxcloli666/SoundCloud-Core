use std::time::{Duration, Instant};

use sc_vless::{VlessEndpoint, VpnBundle, VpnProfileRecord, VpnServerRecord, VpnTier};
use uuid::Uuid;

use super::ServerPool;

fn server(name: &str, priority: i32, port: u16) -> VpnServerRecord {
    let uri = format!(
        "vless://11111111-2222-3333-4444-555555555555@198.51.100.1:{port}?security=reality&type=tcp&sni=www.cloudflare.com&fp=chrome&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sid=aabbccdd"
    );
    VpnServerRecord {
        id: Uuid::new_v4(),
        name: name.to_string(),
        priority,
        tags: vec![],
        endpoint: VlessEndpoint::parse(&uri).unwrap(),
    }
}

fn bundle() -> (VpnBundle, Uuid, Uuid, Uuid) {
    let s1 = server("cheap-1", 10, 443);
    let s2 = server("cheap-2", 20, 444);
    let s3 = server("whitelist-3", 5, 445);
    let (id1, id2, id3) = (s1.id, s2.id, s3.id);
    let bundle = VpnBundle {
        version: 1,
        issued_at: 100,
        expires_at: 9999,
        tier: VpnTier::Star,
        profiles: vec![
            VpnProfileRecord {
                id: Uuid::new_v4(),
                name: "bypass-expensive".into(),
                tier: VpnTier::Star,
                priority: 50,
                servers: vec![s3],
            },
            VpnProfileRecord {
                id: Uuid::new_v4(),
                name: "standard".into(),
                tier: VpnTier::Star,
                priority: 10,
                servers: vec![s2, s1],
            },
        ],
    };
    (bundle, id1, id2, id3)
}

#[test]
fn orders_by_profile_then_server_priority_with_backoff_and_climb_back() {
    let (bundle, id1, id2, id3) = bundle();
    let mut pool = ServerPool::default();
    pool.load_bundle(bundle);
    let now = Instant::now();

    let order: Vec<_> = pool
        .ordered_candidates(now)
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(order, vec![id1, id2, id3]);

    pool.mark_failure(id1, now);
    pool.mark_failure(id2, now);
    pool.mark_success(id3);

    let after_fail: Vec<_> = pool
        .ordered_candidates(now + Duration::from_secs(1))
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(after_fail[0], id3);
    assert!(pool.higher_priority_candidates(now + Duration::from_secs(1)).is_empty());

    let climb: Vec<_> = pool
        .higher_priority_candidates(now + Duration::from_secs(10))
        .into_iter()
        .map(|c| c.id)
        .collect();
    assert_eq!(climb, vec![id1, id2]);

    pool.mark_success(id1);
    assert!(
        pool.higher_priority_candidates(now + Duration::from_secs(10))
            .is_empty()
    );
    let status = pool.status(true);
    assert_eq!(status.active_profile.as_deref(), Some("standard"));
    assert_eq!(status.active_server.as_deref(), Some("cheap-1"));
}
