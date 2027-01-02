use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use sc_net::{Net, NetConfig, SystemProxy, wreq};
use sc_netcheck::model::{Internet, TargetId, Trigger, VpnProbeInfo};
use sc_netcheck::{report, status, targets};
use sc_vless::{VlessEndpoint, VpnBundle, VpnProfileRecord, VpnServerRecord, VpnTier};
use tempfile::tempdir;
use tokio::net::TcpListener;
use uuid::Uuid;

fn test_bundle() -> VpnBundle {
    let uri = "vless://11111111-2222-3333-4444-555555555555@198.51.100.10:443?security=reality&type=tcp&sni=www.cloudflare.com&fp=chrome&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sid=aabbccdd";
    VpnBundle {
        version: 3,
        issued_at: 1_700_000_000,
        expires_at: 2_000_000_000,
        tier: VpnTier::Star,
        profiles: vec![VpnProfileRecord {
            id: Uuid::new_v4(),
            name: "eu-primary".into(),
            tier: VpnTier::Star,
            priority: 10,
            servers: vec![VpnServerRecord {
                id: Uuid::new_v4(),
                name: "de-1".into(),
                priority: 10,
                tags: vec![],
                endpoint: VlessEndpoint::parse(uri).unwrap(),
            }],
        }],
    }
}

#[test]
fn targets_for_omits_vpn_when_inactive_and_includes_it_when_active() {
    let tmp = tempdir().unwrap();
    let net = Net::new(NetConfig::new(
        tmp.path().join("data"),
        tmp.path().join("cache"),
    ))
    .unwrap();
    net.edge().set_pool(vec!["r1".into()], Vec::new());

    let inactive_targets = targets::targets_for(&net, false);
    assert!(
        !inactive_targets.iter().any(|t| t.id == TargetId::Vpn),
        "VPN target must be omitted when VPN is inactive"
    );

    net.vpn().apply_bundle(test_bundle(), None).unwrap();
    assert!(!net.vpn_active());
    let loaded_but_inactive = targets::targets_for(&net, false);
    assert!(
        !loaded_but_inactive.iter().any(|t| t.id == TargetId::Vpn),
        "VPN target must remain omitted when bundle is loaded but VPN is inactive"
    );

    net.edge().escalate_vpn("api", "relays and pro failed");
    assert!(net.vpn_active());

    let active_targets = targets::targets_for(&net, false);
    let vpn_target = active_targets
        .iter()
        .find(|t| t.id == TargetId::Vpn)
        .expect("VPN target must be included when VPN is active");
    assert_eq!(vpn_target.node.as_deref(), Some("de-1"));
    assert!(!vpn_target.host.contains("198.51.100.10"));
    assert!(vpn_target.host.contains("relay.scnative.dev"));
}

#[test]
fn vpn_target_report_text_shows_safe_metadata_and_no_secrets() {
    let mut check = sc_netcheck::TargetCheck::pending(
        TargetId::Vpn,
        Some("de-1".into()),
        "r1.relay.scnative.dev".into(),
    );
    check.ok = true;
    check.proxied = true;
    check.vpn = Some(VpnProbeInfo {
        profile_name: "eu-primary".into(),
        server_name: "de-1".into(),
        transport: "tcp".into(),
        security: "reality".into(),
    });
    let mut rep = sc_netcheck::model::NetReport {
        version: sc_netcheck::model::REPORT_VERSION,
        at_ms: 1_790_000_000_000,
        trigger: sc_netcheck::model::Trigger::Manual,
        reason: None,
        duration_ms: 120,
        app: sc_netcheck::model::ReportAppInfo::default(),
        verdict: sc_netcheck::model::Verdict::Ok,
        hint: sc_netcheck::model::Hint::None,
        remote: sc_netcheck::model::Remote::Up,
        internet: sc_netcheck::model::Internet::Online,
        targets: vec![check],
        doh: Vec::new(),
        env: None,
        probe_missing: true,
        edge: sc_netcheck::model::EdgeSnapshot {
            pins: vec![("api".into(), 300_000)],
            pool: vec!["r1".into()],
            pro: Vec::new(),
            vpn: vec!["api".into()],
        },
        recent: Vec::new(),
        addrs: Vec::new(),
        volume: None,
        relay_volume: Vec::new(),
        pro_volume: Vec::new(),
        call: None,
    };
    sc_netcheck::scrub::report(&mut rep);
    let txt = report::text(&rep);
    assert!(txt.contains("vpn eu-primary/de-1 (tcp/reality)"), "{txt}");
    assert!(txt.contains("api vpn"), "{txt}");
    assert!(!txt.contains("vless://"));
    assert!(!txt.contains("pbk="));
    assert!(!txt.contains("sid="));
}

struct DeadProxy(String);

impl SystemProxy for DeadProxy {
    fn proxy_for(&self, _uri: &wreq::Uri) -> Option<wreq::Proxy> {
        wreq::Proxy::all(&self.0).ok()
    }
}

fn bundle_for_port(port: u16) -> VpnBundle {
    let uri = format!(
        "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:{port}?security=reality&type=tcp&sni=www.cloudflare.com&fp=chrome&pbk=AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE&sid=aabbccdd"
    );
    VpnBundle {
        version: 4,
        issued_at: 1_700_000_000,
        expires_at: 2_000_000_000,
        tier: VpnTier::Star,
        profiles: vec![VpnProfileRecord {
            id: Uuid::new_v4(),
            name: "eu-primary".into(),
            tier: VpnTier::Star,
            priority: 10,
            servers: vec![VpnServerRecord {
                id: Uuid::new_v4(),
                name: "de-1".into(),
                priority: 10,
                tags: vec![],
                endpoint: VlessEndpoint::parse(&uri).unwrap(),
            }],
        }],
    }
}

#[tokio::test]
async fn non_vpn_targets_and_internet_bypass_vpn_while_vpn_target_dials_vpn() {
    let tmp = tempdir().unwrap();

    let dead_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let dead_port = dead_listener.local_addr().unwrap().port();
    drop(dead_listener);

    let vpn_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let vpn_port = vpn_listener.local_addr().unwrap().port();
    let vpn_hits = Arc::new(AtomicUsize::new(0));
    let seen = vpn_hits.clone();
    let vpn_task = tokio::spawn(async move {
        while let Ok((socket, _)) = vpn_listener.accept().await {
            seen.fetch_add(1, Ordering::SeqCst);
            drop(socket);
        }
    });

    let mut cfg = NetConfig::new(tmp.path().join("data"), tmp.path().join("cache"));
    cfg.system_proxy = Some(Arc::new(DeadProxy(format!("http://127.0.0.1:{dead_port}"))));
    cfg.vpn_allow_loopback = true;
    let net = Net::new(cfg).unwrap();
    net.edge().set_pool(vec!["r1".into()], Vec::new());
    net.vpn().apply_bundle(bundle_for_port(vpn_port), None).unwrap();
    net.edge().escalate_vpn("api", "test");
    assert!(net.vpn_active());

    assert_eq!(status::internet(net.direct_client()).await, Internet::Offline);
    assert_eq!(status::internet(net.client()).await, Internet::Offline);
    assert_eq!(vpn_hits.load(Ordering::SeqCst), 0);

    let relay_target = targets::Target {
        id: TargetId::Relay,
        node: Some("r1".into()),
        host: "r1.relay.scnative.dev".into(),
    };
    let relay_check = targets::check(&net, &relay_target, None, Trigger::Auto).await;
    assert!(!relay_check.ok);
    assert_eq!(vpn_hits.load(Ordering::SeqCst), 0);

    let vpn_target = targets::Target {
        id: TargetId::Vpn,
        node: Some("de-1".into()),
        host: "r1.relay.scnative.dev".into(),
    };
    let _vpn_check = targets::check(&net, &vpn_target, None, Trigger::Manual).await;
    assert!(vpn_hits.load(Ordering::SeqCst) >= 1);

    vpn_task.abort();
}
