use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::{STANDARD as BASE64, URL_SAFE_NO_PAD};
use ed25519_dalek::SigningKey;
use sc_net::sc_vless::reality::RealityServerConfig;
use sc_net::sc_vless::{
    ServerAcceptOutcome, ServerSecurity, ServerTransport, VlessEndpoint, VlessServer,
    VlessServerConfig, VpnBundle, VpnProfileRecord, VpnServerRecord, VpnTier, hash_user_id,
    seal_bundle,
};
use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;
use uuid::Uuid;
use x25519_dalek::{PublicKey, StaticSecret};

pub const TEST_UUID: &str = "11111111-2222-3333-4444-555555555555";
pub const TEST_SID: &str = "aabbccdd";
pub const TEST_KID: &str = "k1";

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

pub fn gen_signing_keys() -> (SigningKey, String) {
    let mut seed = [0u8; 32];
    getrandom::fill(&mut seed).unwrap();
    let sk = SigningKey::from_bytes(&seed);
    let pk_b64 = BASE64.encode(sk.verifying_key().to_bytes());
    (sk, format!("{TEST_KID}:{pk_b64}"))
}

pub fn gen_reality_keypair() -> ([u8; 32], String) {
    let mut priv_bytes = [0u8; 32];
    getrandom::fill(&mut priv_bytes).unwrap();
    let sk = StaticSecret::from(priv_bytes);
    let pk = PublicKey::from(&sk).to_bytes();
    (priv_bytes, URL_SAFE_NO_PAD.encode(pk))
}

pub async fn dead_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    port
}

pub async fn spawn_forwarding_vless_server(
    cfg: VlessServerConfig,
    backend_addr: SocketAddr,
) -> (u16, Arc<AtomicUsize>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();
    let server = VlessServer::new(cfg);

    let handle = tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let srv = server.clone();
            let hits = hits_clone.clone();
            tokio::spawn(async move {
                if let Ok(ServerAcceptOutcome::Connected { mut stream, .. }) =
                    srv.accept_stream(tcp).await
                {
                    hits.fetch_add(1, Ordering::SeqCst);
                    if let Ok(mut upstream) = TcpStream::connect(backend_addr).await {
                        let _ = tokio::io::copy_bidirectional(&mut stream, &mut upstream).await;
                    }
                }
            });
        }
    });
    (port, hits, handle)
}

pub fn reality_server_config(priv_key: [u8; 32]) -> VlessServerConfig {
    let uuid_bytes = *Uuid::parse_str(TEST_UUID).unwrap().as_bytes();
    VlessServerConfig {
        security: ServerSecurity::Reality(RealityServerConfig {
            private_key: priv_key,
            short_ids: vec![vec![0xaa, 0xbb, 0xcc, 0xdd]],
            server_names: vec!["www.cloudflare.com".into()],
            max_time_diff_secs: 120,
            dest: String::new(),
        }),
        transport: ServerTransport::Tcp,
        allowed_uuids: vec![uuid_bytes],
    }
}

pub fn reality_uri(port: u16, pbk_b64: &str) -> String {
    format!(
        "vless://{TEST_UUID}@127.0.0.1:{port}?security=reality&type=tcp&sni=www.cloudflare.com&fp=chrome&pbk={pbk_b64}&sid={TEST_SID}"
    )
}

pub fn make_bundle(version: u64, servers: Vec<(&str, i32, &str)>) -> VpnBundle {
    let now = now_unix();
    let records = servers
        .into_iter()
        .map(|(name, priority, uri)| VpnServerRecord {
            id: Uuid::new_v4(),
            name: name.to_string(),
            priority,
            tags: vec![],
            endpoint: VlessEndpoint::parse(uri).unwrap(),
        })
        .collect();
    VpnBundle {
        version,
        issued_at: now,
        expires_at: now + 3600,
        tier: VpnTier::Star,
        profiles: vec![VpnProfileRecord {
            id: Uuid::new_v4(),
            name: "eu-main".to_string(),
            tier: VpnTier::Star,
            priority: 10,
            servers: records,
        }],
    }
}

pub fn serve_mock_api_on(
    listener: TcpListener,
    bundle: VpnBundle,
    signing_key: SigningKey,
    expected_user_id: String,
    expected_session: String,
) -> JoinHandle<()> {
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let bundle = bundle.clone();
            let signing_key = signing_key.clone();
            let user_id = expected_user_id.clone();
            let session = expected_session.clone();
            tokio::spawn(async move {
                let Some((req_line, headers, body)) = read_http_request(&mut socket).await else {
                    return;
                };
                if req_line.starts_with("POST /vpn/config") {
                    if !headers
                        .to_ascii_lowercase()
                        .contains(&format!("x-session-id: {}", session.to_ascii_lowercase()))
                    {
                        let _ = write_http(&mut socket, 401, "application/json", b"{}").await;
                        return;
                    }
                    let parsed: Value = serde_json::from_slice(&body).unwrap();
                    let pk_vec = BASE64
                        .decode(parsed["client_eph_pk"].as_str().unwrap())
                        .unwrap();
                    let pk: [u8; 32] = pk_vec.try_into().unwrap();
                    let sealed = seal_bundle(
                        &bundle,
                        &pk,
                        &hash_user_id(&user_id),
                        TEST_KID,
                        &signing_key,
                    )
                    .unwrap();
                    let resp = serde_json::json!({
                        "version": bundle.version,
                        "not_modified": false,
                        "envelope": BASE64.encode(sealed),
                    });
                    let _ = write_http(
                        &mut socket,
                        200,
                        "application/json",
                        resp.to_string().as_bytes(),
                    )
                    .await;
                } else {
                    let _ = write_http(
                        &mut socket,
                        200,
                        "application/json",
                        br#"{"via":"real-backend"}"#,
                    )
                    .await;
                }
            });
        }
    })
}

async fn read_http_request(socket: &mut TcpStream) -> Option<(String, String, Vec<u8>)> {
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    let header_end;
    loop {
        let n = socket.read(&mut buf).await.ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&buf[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
    }
    let head = String::from_utf8_lossy(&raw[..header_end]).into_owned();
    let req_line = head.lines().next().unwrap_or("").to_string();
    let content_len: usize = head
        .lines()
        .find_map(|line| {
            let (k, v) = line.split_once(':')?;
            k.trim()
                .eq_ignore_ascii_case("content-length")
                .then(|| v.trim().parse().ok())
                .flatten()
        })
        .unwrap_or(0);
    let mut body = raw[header_end..].to_vec();
    while body.len() < content_len {
        let n = socket.read(&mut buf).await.ok()?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&buf[..n]);
    }
    body.truncate(content_len);
    Some((req_line, head, body))
}

async fn write_http(
    socket: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} OK\r\ncontent-type: {content_type}\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    socket.write_all(head.as_bytes()).await?;
    socket.write_all(body).await?;
    socket.flush().await
}
