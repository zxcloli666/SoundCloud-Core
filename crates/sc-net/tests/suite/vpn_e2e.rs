use std::sync::atomic::Ordering;

use sc_net::sc_vless::{ServerSecurity, ServerTransport, VlessServerConfig};
use sc_net::{Net, NetConfig, Tier, VpnAccountSnapshot};
use tempfile::tempdir;
use tokio::net::TcpListener;
use uuid::Uuid;

use crate::vpn_helpers::{
    TEST_SID, TEST_UUID, dead_port, gen_reality_keypair, gen_signing_keys, make_bundle,
    reality_server_config, reality_uri, serve_mock_api_on, spawn_forwarding_vless_server,
};
use crate::vpn_tls_helper::build_test_tls_configs;

#[tokio::test]
async fn vpn_bypasses_normal_traffic_escalates_on_total_failure_and_seals_cache() {
    let tmp = tempdir().unwrap();
    let (signing_key, verify_csv) = gen_signing_keys();
    let (priv_key, pbk_b64) = gen_reality_keypair();
    let dead_srv_port = dead_port().await;

    let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_addr = api_listener.local_addr().unwrap();
    let (vless_port, hits, vless_handle) =
        spawn_forwarding_vless_server(reality_server_config(priv_key), backend_addr).await;

    let bundle = make_bundle(
        7,
        vec![
            ("server1", 10, &reality_uri(dead_srv_port, &pbk_b64)),
            ("server2", 20, &reality_uri(vless_port, &pbk_b64)),
        ],
    );
    let backend_handle = serve_mock_api_on(
        api_listener,
        bundle,
        signing_key,
        "user-42".into(),
        "sess-secret".into(),
    );

    let mut cfg = NetConfig::new(tmp.path().join("data"), tmp.path().join("cache"));
    cfg.vpn_verify_keys = Some(verify_csv);
    cfg.vpn_config_url = Some(format!("http://{backend_addr}/vpn/config"));
    cfg.vpn_allow_loopback = true;
    let net = Net::new(cfg).unwrap();

    let direct_body = net
        .client()
        .get(format!("http://{backend_addr}/ok"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(direct_body, r#"{"via":"real-backend"}"#);
    assert_eq!(hits.load(Ordering::SeqCst), 0);
    assert!(!net.vpn_active());

    let snap = VpnAccountSnapshot {
        user_id: "user-42".into(),
        session_id: "sess-secret".into(),
        is_star: true,
    };
    let status = net.on_vpn_account_change(Some(snap)).await.unwrap();
    assert!(status.has_config);
    assert!(!status.active);
    assert_eq!(status.bundle_version, Some(7));
    assert_eq!(status.server_count, 2);

    let cache_path = tmp.path().join("data").join("vpn_cache.bin");
    let raw_cache = std::fs::read(&cache_path).unwrap();
    assert!(!raw_cache.is_empty());
    let raw_str = String::from_utf8_lossy(&raw_cache);
    assert!(!raw_str.contains("vless://"));
    assert!(!raw_str.contains(TEST_UUID));
    assert!(!raw_str.contains(&pbk_b64));
    assert!(!raw_str.contains(TEST_SID));
    assert!(!raw_str.contains("127.0.0.1"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&cache_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    net.edge().set_pool(vec!["r1".into()], Vec::new());
    net.edge().set_pros(vec!["p1".into()]);
    net.edge().escalate_all("relays dead");
    for _ in 0..3 {
        net.edge().note("api", Tier::Relay, false);
        net.edge().note("api", Tier::Pro, false);
    }
    assert!(net.vpn_active());
    assert_eq!(net.edge().vpn_pins(), vec!["api".to_string()]);

    let tunneled_body = net
        .client()
        .get(format!("http://{backend_addr}/ok"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(tunneled_body, r#"{"via":"real-backend"}"#);
    assert!(hits.load(Ordering::SeqCst) >= 1);
    let active_status = net.vpn_status();
    assert!(active_status.active);
    assert_eq!(active_status.active_profile.as_deref(), Some("eu-main"));
    assert_eq!(active_status.active_server.as_deref(), Some("server2"));

    let cleared = net.on_vpn_account_change(None).await.unwrap();
    assert!(!cleared.active);
    assert!(!cleared.has_config);
    assert_eq!(cleared.server_count, 0);
    assert!(!cache_path.exists());
    assert!(net.edge().vpn_pins().is_empty());

    vless_handle.abort();
    backend_handle.abort();
}

#[tokio::test]
async fn cached_bundle_hydrates_offline_and_tls_vless_tunnels_while_loopback_bypasses_by_default() {
    let tmp = tempdir().unwrap();
    let (server_tls, roots) = build_test_tls_configs("vpn.test.local");
    let (signing_key, verify_csv) = gen_signing_keys();
    let dead_api = dead_port().await;

    let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_addr = api_listener.local_addr().unwrap();
    let backend_handle = serve_mock_api_on(
        api_listener,
        make_bundle(1, vec![]),
        signing_key,
        "user-offline".into(),
        "sess".into(),
    );

    let uuid_bytes = *Uuid::parse_str(TEST_UUID).unwrap().as_bytes();
    let tls_cfg = VlessServerConfig {
        security: ServerSecurity::Tls(server_tls),
        transport: ServerTransport::Tcp,
        allowed_uuids: vec![uuid_bytes],
    };
    let (vless_port, hits, vless_handle) =
        spawn_forwarding_vless_server(tls_cfg, backend_addr).await;

    let tls_uri = format!(
        "vless://{TEST_UUID}@127.0.0.1:{vless_port}?security=tls&type=tcp&sni=vpn.test.local"
    );
    let bundle = make_bundle(42, vec![("tls-srv", 5, &tls_uri)]);

    let mut first_cfg = NetConfig::new(tmp.path().join("data"), tmp.path().join("cache"));
    first_cfg.vpn_custom_roots = Some(roots.clone());
    let first_net = Net::new(first_cfg).unwrap();
    first_net
        .vpn()
        .apply_bundle(bundle, Some("user-offline"))
        .unwrap();

    let mut offline_cfg = NetConfig::new(tmp.path().join("data"), tmp.path().join("cache"));
    offline_cfg.vpn_verify_keys = Some(verify_csv);
    offline_cfg.vpn_config_url = Some(format!("http://127.0.0.1:{dead_api}/vpn/config"));
    offline_cfg.vpn_custom_roots = Some(roots);
    offline_cfg.vpn_allow_loopback = false;
    let offline_net = Net::new(offline_cfg).unwrap();

    let snap = VpnAccountSnapshot {
        user_id: "user-offline".into(),
        session_id: "sess".into(),
        is_star: true,
    };
    let status = offline_net.on_vpn_account_change(Some(snap)).await.unwrap();
    assert!(status.has_config);
    assert_eq!(status.bundle_version, Some(42));
    assert_eq!(status.server_count, 1);

    offline_net.edge().escalate_vpn("api", "test");
    assert!(offline_net.vpn_active());

    let body = offline_net
        .client()
        .get(format!("http://{backend_addr}/ok"))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(body, r#"{"via":"real-backend"}"#);
    assert_eq!(hits.load(Ordering::SeqCst), 0);

    let outcome = offline_net
        .probe_active_vpn("127.0.0.1", backend_addr.port(), "/ok", false)
        .await
        .unwrap();
    assert_eq!(outcome.status, Some(200));
    assert_eq!(outcome.server.server_name, "tls-srv");
    assert_eq!(outcome.server.security, "tls");
    assert_eq!(outcome.server.transport, "tcp");
    assert!(hits.load(Ordering::SeqCst) >= 1);

    vless_handle.abort();
    backend_handle.abort();
}
