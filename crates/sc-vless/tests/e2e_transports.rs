#![cfg(all(feature = "client", feature = "server"))]

mod common;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sc_vless::reality::{RealityClientConfig, RealityServerConfig, connect_reality};
use sc_vless::{
    Fingerprint, Flow, ServerAcceptOutcome, ServerSecurity, ServerTransport, TargetAddr,
    VlessDialer, VlessEndpoint, VlessServer, VlessServerConfig,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};

const TEST_UUID_STR: &str = "11111111-2222-3333-4444-555555555555";

fn test_uuid_bytes() -> [u8; 16] {
    *Uuid::parse_str(TEST_UUID_STR).unwrap().as_bytes()
}

fn gen_reality_keypair() -> ([u8; 32], [u8; 32], String) {
    let mut priv_bytes = [0u8; 32];
    getrandom::fill(&mut priv_bytes).unwrap();
    let sk = StaticSecret::from(priv_bytes);
    let pk = PublicKey::from(&sk).to_bytes();
    (priv_bytes, pk, URL_SAFE_NO_PAD.encode(pk))
}

async fn spawn_echo_vless_server(
    cfg: VlessServerConfig,
) -> (u16, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = VlessServer::new(cfg);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((tcp, _)) = listener.accept().await else {
                break;
            };
            let srv = server.clone();
            tokio::spawn(async move {
                match srv.accept_stream(tcp).await {
                    Ok(ServerAcceptOutcome::Connected {
                        peer,
                        target,
                        port,
                        mut stream,
                    }) => {
                        assert_eq!(peer.uuid, Uuid::parse_str(TEST_UUID_STR).unwrap());
                        assert_eq!(target, TargetAddr::Domain("api.soundcloud.com".into()));
                        assert_eq!(port, 443);
                        let mut buf = [0u8; 4096];
                        while let Ok(n) = stream.read(&mut buf).await {
                            if n == 0 {
                                break;
                            }
                            if stream.write_all(&buf[..n]).await.is_err() {
                                break;
                            }
                            let _ = stream.flush().await;
                        }
                    }
                    Ok(ServerAcceptOutcome::DecoyForwarded)
                    | Ok(ServerAcceptOutcome::XhttpUpstreamHandled) => {}
                    Err(_) => {}
                }
            });
        }
    });
    (port, handle)
}

async fn roundtrip_echo(dialer: &VlessDialer, ep: &VlessEndpoint, payload: &[u8]) {
    let mut stream = dialer
        .connect(ep, "api.soundcloud.com", 443)
        .await
        .expect("vless connect");
    stream.write_all(payload).await.expect("write payload");
    stream.flush().await.expect("flush payload");

    let mut received = vec![0u8; payload.len()];
    stream
        .read_exact(&mut received)
        .await
        .expect("read echoed payload");
    assert_eq!(received, payload);
    let _ = stream.shutdown().await;
}

#[tokio::test]
async fn e2e_tcp_reality_all_fingerprints() {
    let (priv_key, _pub_key, pbk_b64) = gen_reality_keypair();
    let cfg = VlessServerConfig {
        security: ServerSecurity::Reality(RealityServerConfig {
            private_key: priv_key,
            short_ids: vec![vec![0xaa, 0xbb, 0xcc, 0xdd]],
            server_names: vec!["www.cloudflare.com".into()],
            max_time_diff_secs: 120,
            dest: String::new(),
        }),
        transport: ServerTransport::Tcp,
        allowed_uuids: vec![test_uuid_bytes()],
    };
    let (port, handle) = spawn_echo_vless_server(cfg).await;
    let dialer = VlessDialer::new();

    for fp in ["chrome", "firefox", "safari", "random"] {
        let uri = format!(
            "vless://{TEST_UUID_STR}@127.0.0.1:{port}?security=reality&type=tcp&sni=www.cloudflare.com&fp={fp}&pbk={pbk_b64}&sid=aabbccdd"
        );
        let ep = VlessEndpoint::parse(&uri).unwrap();
        let payload = vec![0x42u8; 24 * 1024];
        roundtrip_echo(&dialer, &ep, &payload).await;
    }
    handle.abort();
}

#[tokio::test]
async fn e2e_tcp_reality_vision_tls_and_raw() {
    let (priv_key, _pub_key, pbk_b64) = gen_reality_keypair();
    let cfg = VlessServerConfig {
        security: ServerSecurity::Reality(RealityServerConfig {
            private_key: priv_key,
            short_ids: vec![vec![0x12, 0x34]],
            server_names: vec!["example.com".into()],
            max_time_diff_secs: 120,
            dest: String::new(),
        }),
        transport: ServerTransport::Tcp,
        allowed_uuids: vec![test_uuid_bytes()],
    };
    let (port, handle) = spawn_echo_vless_server(cfg).await;
    let dialer = VlessDialer::new();
    let uri = format!(
        "vless://{TEST_UUID_STR}@127.0.0.1:{port}?security=reality&type=tcp&flow=xtls-rprx-vision&sni=example.com&fp=chrome&pbk={pbk_b64}&sid=1234"
    );
    let ep = VlessEndpoint::parse(&uri).unwrap();
    assert_eq!(ep.flow, Flow::XtlsRprxVision);

    let mut stream = dialer.connect(&ep, "api.soundcloud.com", 443).await.unwrap();
    let fake_tls_hs = [0x16, 0x03, 0x01, 0x00, 0x08, 1, 2, 3, 4, 5, 6, 7, 8];
    let fake_tls_app = [0x17, 0x03, 0x03, 0x00, 0x06, 9, 10, 11, 12, 13, 14];
    let bulk = vec![0x7au8; 32 * 1024];

    for chunk in [&fake_tls_hs[..], &fake_tls_app[..], &bulk[..]] {
        stream.write_all(chunk).await.unwrap();
        stream.flush().await.unwrap();
        let mut echoed = vec![0u8; chunk.len()];
        stream.read_exact(&mut echoed).await.unwrap();
        assert_eq!(echoed, chunk);
    }
    handle.abort();
}

#[tokio::test]
async fn e2e_tcp_ws_httpupgrade_over_tls() {
    let (server_tls, roots) = common::build_test_tls_configs("localhost");
    let dialer = VlessDialer::with_root_store(roots);

    for (srv_tr, query) in [
        (ServerTransport::Tcp, "type=tcp"),
        (ServerTransport::Ws { path: "/ws".into() }, "type=ws&path=%2Fws"),
        (
            ServerTransport::HttpUpgrade { path: "/up".into() },
            "type=httpupgrade&path=%2Fup",
        ),
    ] {
        let cfg = VlessServerConfig {
            security: ServerSecurity::Tls(server_tls.clone()),
            transport: srv_tr,
            allowed_uuids: vec![test_uuid_bytes()],
        };
        let (port, handle) = spawn_echo_vless_server(cfg).await;
        let uri = format!(
            "vless://{TEST_UUID_STR}@127.0.0.1:{port}?security=tls&sni=localhost&{query}"
        );
        let ep = VlessEndpoint::parse(&uri).unwrap();
        let payload = vec![0x55u8; 18 * 1024];
        roundtrip_echo(&dialer, &ep, &payload).await;
        handle.abort();
    }
}

#[tokio::test]
async fn e2e_xhttp_all_modes_over_reality_and_tls() {
    let (priv_key, _pub_key, pbk_b64) = gen_reality_keypair();
    let reality_cfg = VlessServerConfig {
        security: ServerSecurity::Reality(RealityServerConfig {
            private_key: priv_key,
            short_ids: vec![vec![0xab, 0xcd]],
            server_names: vec!["cdn.example.com".into()],
            max_time_diff_secs: 120,
            dest: String::new(),
        }),
        transport: ServerTransport::Xhttp {
            path: "/xhttp".into(),
        },
        allowed_uuids: vec![test_uuid_bytes()],
    };
    let (r_port, r_handle) = spawn_echo_vless_server(reality_cfg).await;
    let dialer = VlessDialer::new();

    for mode in ["auto", "stream-one", "stream-up", "packet-up"] {
        let uri = format!(
            "vless://{TEST_UUID_STR}@127.0.0.1:{r_port}?security=reality&type=xhttp&mode={mode}&path=%2Fxhttp&sni=cdn.example.com&pbk={pbk_b64}&sid=abcd"
        );
        let ep = VlessEndpoint::parse(&uri).unwrap();
        roundtrip_echo(&dialer, &ep, b"hello xhttp over reality!").await;
    }
    r_handle.abort();

    let (server_tls, roots) = common::build_test_tls_configs("localhost");
    let tls_dialer = VlessDialer::with_root_store(roots);
    let tls_cfg = VlessServerConfig {
        security: ServerSecurity::Tls(server_tls),
        transport: ServerTransport::Xhttp {
            path: "/split".into(),
        },
        allowed_uuids: vec![test_uuid_bytes()],
    };
    let (t_port, t_handle) = spawn_echo_vless_server(tls_cfg).await;

    for mode in ["stream-one", "stream-up", "packet-up"] {
        let uri = format!(
            "vless://{TEST_UUID_STR}@127.0.0.1:{t_port}?security=tls&type=xhttp&mode={mode}&path=%2Fsplit&sni=localhost"
        );
        let ep = VlessEndpoint::parse(&uri).unwrap();
        let payload = vec![0x33u8; 10 * 1024];
        roundtrip_echo(&tls_dialer, &ep, &payload).await;
    }
    t_handle.abort();
}

#[tokio::test]
async fn reality_active_probe_forwards_to_local_decoy() {
    let decoy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let decoy_addr = decoy_listener.local_addr().unwrap().to_string();
    let decoy_task = tokio::spawn(async move {
        let (mut sock, _) = decoy_listener.accept().await.unwrap();
        let mut probe_bytes = [0u8; 512];
        let n = sock.read(&mut probe_bytes).await.unwrap();
        assert!(n > 5);
        assert_eq!(probe_bytes[0], 0x16);
        sock.write_all(b"DECOY-SITE-RESPONSE-OK").await.unwrap();
        sock.flush().await.unwrap();
    });

    let (priv_key, _pub_key, _) = gen_reality_keypair();
    let (_wrong_priv, wrong_pub, _) = gen_reality_keypair();

    let server_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server_addr = server_listener.local_addr().unwrap();
    let server = VlessServer::new(VlessServerConfig {
        security: ServerSecurity::Reality(RealityServerConfig {
            private_key: priv_key,
            short_ids: vec![vec![0xaa, 0xbb]],
            server_names: vec!["decoy.example.com".into()],
            max_time_diff_secs: 120,
            dest: decoy_addr,
        }),
        transport: ServerTransport::Tcp,
        allowed_uuids: vec![test_uuid_bytes()],
    });

    let srv_task = tokio::spawn(async move {
        let (tcp, _) = server_listener.accept().await.unwrap();
        let outcome = server.accept_stream(tcp).await.unwrap();
        assert!(matches!(outcome, ServerAcceptOutcome::DecoyForwarded));
    });

    let mut probe_sock = TcpStream::connect(server_addr).await.unwrap();
    let mut fake_ch = vec![0x16, 0x03, 0x01, 0x00, 0x30];
    fake_ch.extend_from_slice(&[0x01, 0x00, 0x00, 0x2c]);
    fake_ch.extend_from_slice(&[0x03, 0x03]);
    fake_ch.extend_from_slice(&[0x99u8; 42]);
    probe_sock.write_all(&fake_ch).await.unwrap();
    probe_sock.flush().await.unwrap();

    let mut resp = vec![0u8; 22];
    probe_sock.read_exact(&mut resp).await.unwrap();
    assert_eq!(&resp, b"DECOY-SITE-RESPONSE-OK");
    drop(probe_sock);

    decoy_task.await.unwrap();
    srv_task.await.unwrap();

    let bad_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let bad_addr = bad_listener.local_addr().unwrap();
    let bad_srv = tokio::spawn(async move {
        let (mut tcp, _) = bad_listener.accept().await.unwrap();
        let mut buf = [0u8; 512];
        let _ = tcp.read(&mut buf).await;
        let _ = tcp.write_all(b"HTTP/1.1 400 Bad Request\r\n\r\n").await;
    });
    let tcp = TcpStream::connect(bad_addr).await.unwrap();
    let err = connect_reality(
        tcp,
        &RealityClientConfig {
            sni: "decoy.example.com".into(),
            public_key: wrong_pub,
            short_id: vec![0xaa, 0xbb],
            fingerprint: Fingerprint::Chrome,
            alpn: vec!["h2".into()],
        },
    )
    .await;
    assert!(err.is_err());
    bad_srv.await.unwrap();
}
