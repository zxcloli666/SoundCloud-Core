use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use futures_util::StreamExt;
use sc_net::{Asked, Net, NetConfig, VpnAccountSnapshot};
use tempfile::tempdir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;

use crate::vpn_helpers::{
    gen_reality_keypair, gen_signing_keys, make_bundle, reality_server_config, reality_uri,
    serve_mock_api_on, spawn_forwarding_vless_server,
};

async fn spawn_local_pro_server() -> (String, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let seen = hits.clone();
    let handle = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut raw = Vec::new();
                let mut buf = [0u8; 4096];
                while !raw.windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    raw.extend_from_slice(&buf[..n]);
                }
                let head = String::from_utf8_lossy(&raw);
                let first_line = head.lines().next().unwrap_or("");
                seen.fetch_add(1, Ordering::SeqCst);
                let reply = if first_line.starts_with("POST /open") {
                    let body = r#"{"id":"1","status":200,"headers":[["content-length","2"]]}"#;
                    format!(
                        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else if first_line.starts_with("GET /take/1") {
                    "HTTP/1.1 200 OK\r\nx-pro-end: 1\r\nx-pro-total: 2\r\ncontent-length: 2\r\nconnection: close\r\n\r\nok"
                        .to_string()
                } else {
                    "HTTP/1.1 200 OK\r\ncontent-length: 0\r\nconnection: close\r\n\r\n".to_string()
                };
                let _ = socket.write_all(reply.as_bytes()).await;
                let _ = socket.flush().await;
            });
        }
    });
    (format!("http://{addr}"), hits, handle)
}

#[tokio::test]
async fn health_probe_direct_client_and_pro_client_bypass_vpn_when_active() {
    let tmp = tempdir().unwrap();
    let (signing_key, _verify_csv) = gen_signing_keys();
    let (priv_key, pbk_b64) = gen_reality_keypair();

    let api_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let backend_addr = api_listener.local_addr().unwrap();
    let (vless_port, vless_hits, vless_handle) =
        spawn_forwarding_vless_server(reality_server_config(priv_key), backend_addr).await;
    let bundle = make_bundle(1, vec![("srv-1", 10, &reality_uri(vless_port, &pbk_b64))]);
    let backend_handle = serve_mock_api_on(
        api_listener,
        bundle.clone(),
        signing_key,
        "u1".into(),
        "s1".into(),
    );
    let (pro_node, pro_hits, pro_handle) = spawn_local_pro_server().await;

    let mut cfg = NetConfig::new(tmp.path().join("data"), tmp.path().join("cache"));
    cfg.vpn_allow_loopback = true;
    let net = Net::new(cfg).unwrap();
    net.vpn().apply_bundle(bundle, None).unwrap();
    net.edge().escalate_vpn("api", "test");
    assert!(net.vpn_active());

    let url = format!("http://{backend_addr}/ok");
    let via_client = net
        .client()
        .get(&url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(via_client, r#"{"via":"real-backend"}"#);
    let hits_after_client = vless_hits.load(Ordering::SeqCst);
    assert!(hits_after_client >= 1);

    let via_probe = net
        .probe_client()
        .get(&url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(via_probe, r#"{"via":"real-backend"}"#);
    assert_eq!(vless_hits.load(Ordering::SeqCst), hits_after_client);

    let via_direct = net
        .direct_client()
        .get(&url)
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert_eq!(via_direct, r#"{"via":"real-backend"}"#);
    assert_eq!(vless_hits.load(Ordering::SeqCst), hits_after_client);

    let asked = Asked {
        method: "GET".to_string(),
        url: "https://api.scnative.dev/health".to_string(),
        headers: Vec::new(),
        body: None,
    };
    let mut answer = net.pro().fetch(&pro_node, asked).await.unwrap();
    assert_eq!(answer.status, 200);
    let mut pro_body = Vec::new();
    while let Some(chunk) = answer.body.next().await {
        pro_body.extend_from_slice(&chunk.unwrap());
    }
    assert_eq!(pro_body, b"ok");
    assert!(pro_hits.load(Ordering::SeqCst) >= 2);
    assert_eq!(vless_hits.load(Ordering::SeqCst), hits_after_client);

    vless_handle.abort();
    backend_handle.abort();
    pro_handle.abort();
}

#[test]
fn vpn_account_snapshot_debug_redacts_session_id() {
    let snap = VpnAccountSnapshot {
        user_id: "user-99".to_string(),
        session_id: "secret-session-value-12345".to_string(),
        is_star: true,
    };
    let formatted = format!("{snap:?}");
    assert!(formatted.contains("user-99"), "{formatted}");
    assert!(formatted.contains("<redacted>"), "{formatted}");
    assert!(formatted.contains("is_star: true"), "{formatted}");
    assert!(!formatted.contains("secret-session-value-12345"), "{formatted}");
}

#[test]
fn empty_bundle_unpins_vpn_and_clears_active_state() {
    let tmp = tempdir().unwrap();
    let (_, pbk_b64) = gen_reality_keypair();
    let net = Net::new(NetConfig::new(
        tmp.path().join("data"),
        tmp.path().join("cache"),
    ))
    .unwrap();
    let bundle = make_bundle(1, vec![("srv-1", 10, &reality_uri(443, &pbk_b64))]);
    net.vpn().apply_bundle(bundle, None).unwrap();
    net.edge().escalate_vpn("api", "test");
    assert!(net.vpn_active());
    assert_eq!(net.edge().vpn_pins(), vec!["api".to_string()]);

    net.vpn().apply_bundle(make_bundle(2, vec![]), None).unwrap();
    assert!(!net.vpn_active());
    assert!(!net.vpn().has_servers());
    assert!(net.edge().vpn_pins().is_empty());
}
