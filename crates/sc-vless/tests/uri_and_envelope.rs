#![cfg(all(feature = "uri", feature = "envelope"))]

use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use ed25519_dalek::SigningKey;
use sc_vless::{
    EphemeralKeypair, Fingerprint, Flow, Security, Transport, TransportConfig, VlessEndpoint,
    VlessError, VpnBundle, VpnProfileRecord, VpnServerRecord, VpnTier, XhttpMode, hash_user_id,
    open_bundle, open_local_cache, parse_signing_keys, parse_verify_keys, seal_bundle,
    seal_local_cache,
};
use uuid::Uuid;

fn sample_pbk() -> String {
    URL_SAFE_NO_PAD.encode([7u8; 32])
}

fn sample_reality_uri() -> String {
    format!(
        "vless://11111111-2222-3333-4444-555555555555@edge.example.com:443?encryption=none&security=reality&type=tcp&flow=xtls-rprx-vision&sni=www.cloudflare.com&fp=chrome&pbk={}&sid=aabbccdd&spx=%2Findex#RU-Edge",
        sample_pbk()
    )
}

#[test]
fn parses_reality_vision_and_redacts_secrets() {
    let raw = sample_reality_uri();
    let ep = VlessEndpoint::parse(&raw).expect("parse reality");
    assert_eq!(ep.host, "edge.example.com");
    assert_eq!(ep.port, 443);
    assert_eq!(ep.security, Security::Reality);
    assert_eq!(ep.transport_kind(), Transport::Tcp);
    assert_eq!(ep.flow, Flow::XtlsRprxVision);
    assert_eq!(ep.sni, "www.cloudflare.com");
    assert_eq!(ep.remark.as_deref(), Some("RU-Edge"));
    let r = ep.reality.as_ref().expect("reality config");
    assert_eq!(r.public_key, [7u8; 32]);
    assert_eq!(r.short_id, vec![0xaa, 0xbb, 0xcc, 0xdd]);
    assert_eq!(r.spider_x, "/index");
    assert_eq!(r.fingerprint, Fingerprint::Chrome);

    let dbg = format!("{ep:?}");
    assert!(!dbg.contains("11111111-2222"));
    assert!(!dbg.contains(&sample_pbk()));
    assert!(!dbg.contains("aabbccdd"));
    assert!(dbg.contains("<redacted>"));

    let masked = ep.masked_uri();
    assert!(!masked.contains("11111111-2222"));
    assert!(!masked.contains(&sample_pbk()));
    assert!(!masked.contains("aabbccdd"));
    assert!(masked.contains("vless://***@edge.example.com:443"));
    assert!(masked.contains("pbk=***"));
    assert!(masked.contains("sid=***"));

    let meta = ep.meta();
    assert_eq!(meta.security, "reality");
    assert_eq!(meta.transport, "tcp");
    assert_eq!(meta.flow.as_deref(), Some("xtls-rprx-vision"));
    assert_eq!(meta.sni.as_deref(), Some("www.cloudflare.com"));
    assert_eq!(meta.fingerprint.as_deref(), Some("chrome"));
}

#[test]
fn parses_tls_xhttp_ws_httpupgrade() {
    let xhttp = VlessEndpoint::parse(
        "vless://11111111-2222-3333-4444-555555555555@cdn.example.com:8443?security=tls&type=xhttp&mode=packet-up&path=%2Fsplit&host=cdn.example.com&alpn=h2,http/1.1&fp=firefox",
    )
    .expect("parse xhttp");
    assert_eq!(xhttp.security, Security::Tls);
    assert_eq!(
        xhttp.transport,
        TransportConfig::Xhttp {
            path: "/split".into(),
            host: Some("cdn.example.com".into()),
            mode: XhttpMode::PacketUp,
            extra: None,
        }
    );
    assert_eq!(xhttp.fingerprint(), Some(Fingerprint::Firefox));

    let ws = VlessEndpoint::parse(
        "vless://11111111-2222-3333-4444-555555555555@[2001:db8::1]:443?security=tls&type=ws&path=%2Fws&sni=ws.example.com",
    )
    .expect("parse ws ipv6");
    assert_eq!(ws.host, "2001:db8::1");
    assert!(ws.masked_uri().contains("@[2001:db8::1]:443"));

    let upgrade = VlessEndpoint::parse(
        "vless://11111111-2222-3333-4444-555555555555@up.example.com:443?security=tls&type=httpupgrade&path=%2Fup",
    )
    .expect("parse httpupgrade");
    assert_eq!(upgrade.transport_kind(), Transport::HttpUpgrade);
}

#[test]
fn rejects_insecure_and_malformed_uris() {
    let err = VlessEndpoint::parse(
        "vless://11111111-2222-3333-4444-555555555555@a.example.com:443?security=none",
    )
    .unwrap_err();
    assert!(matches!(err, VlessError::InsecureNotAllowed("security=none")));

    let err = VlessEndpoint::parse(
        "vless://11111111-2222-3333-4444-555555555555@a.example.com:443?security=tls&allowInsecure=1",
    )
    .unwrap_err();
    assert!(matches!(
        err,
        VlessError::InsecureNotAllowed("allowInsecure=1")
    ));

    assert!(VlessEndpoint::parse("vmess://bad").is_err());
    assert!(
        VlessEndpoint::parse(
            "vless://not-a-uuid@a.example.com:443?security=tls"
        )
        .is_err()
    );
    assert!(
        VlessEndpoint::parse(&format!(
            "vless://11111111-2222-3333-4444-555555555555@a.example.com:443?security=reality&pbk={}",
            sample_pbk()
        ))
        .is_err()
    );
    assert!(
        VlessEndpoint::parse(
            "vless://11111111-2222-3333-4444-555555555555@a.example.com:443?security=tls&type=ws&flow=xtls-rprx-vision"
        )
        .is_err()
    );
}

fn sample_bundle() -> VpnBundle {
    let ep = VlessEndpoint::parse(&sample_reality_uri()).unwrap();
    VpnBundle {
        version: 42,
        issued_at: 1_700_000_000,
        expires_at: 1_700_003_600,
        tier: VpnTier::Star,
        profiles: vec![VpnProfileRecord {
            id: Uuid::from_u128(1),
            name: "STAR EU".into(),
            tier: VpnTier::Star,
            priority: 10,
            servers: vec![VpnServerRecord {
                id: Uuid::from_u128(2),
                name: "Zurich #1".into(),
                priority: 10,
                tags: vec!["whitelist".into(), "exit".into()],
                endpoint: ep,
            }],
        }],
    }
}

#[test]
fn envelope_roundtrip_and_security_rejections() {
    let seed = [42u8; 32];
    let sk = SigningKey::from_bytes(&seed);
    let vk = sk.verifying_key();

    let signing_csv = format!("k1:{}", STANDARD.encode(seed));
    let verify_csv = format!("k1:{}", STANDARD.encode(vk.to_bytes()));
    let signing_ring = parse_signing_keys(&signing_csv).unwrap();
    let verify_ring = parse_verify_keys(&verify_csv).unwrap();

    let bundle = sample_bundle();
    let user_hash = hash_user_id("user-123");
    let client_kp = EphemeralKeypair::generate().unwrap();
    let client_pk = client_kp.public_key();

    let sealed = seal_bundle(
        &bundle,
        &client_pk,
        &user_hash,
        "k1",
        signing_ring.find("k1").unwrap(),
    )
    .unwrap();

    let mut tampered = sealed.clone();
    let last = tampered.len() - 1;
    tampered[last] ^= 0x01;
    let kp_tamper = EphemeralKeypair::generate().unwrap();
    assert!(matches!(
        open_bundle(&tampered, kp_tamper, &user_hash, &verify_ring, 1_700_000_100),
        Err(VlessError::InvalidSignature)
    ));

    let wrong_ring = parse_verify_keys(&format!("k2:{}", STANDARD.encode(vk.to_bytes()))).unwrap();
    let kp_wrong_key = EphemeralKeypair::generate().unwrap();
    assert!(matches!(
        open_bundle(&sealed, kp_wrong_key, &user_hash, &wrong_ring, 1_700_000_100),
        Err(VlessError::UnknownKeyId(_))
    ));

    let wrong_user = hash_user_id("user-999");
    let kp_clone_secret = [9u8; 32];
    let client_kp2 = EphemeralKeypair::from_secret(kp_clone_secret);
    let sealed2 = seal_bundle(
        &bundle,
        &client_kp2.public_key(),
        &user_hash,
        "k1",
        signing_ring.find("k1").unwrap(),
    )
    .unwrap();
    assert!(matches!(
        open_bundle(
            &sealed2,
            EphemeralKeypair::from_secret(kp_clone_secret),
            &wrong_user,
            &verify_ring,
            1_700_000_100,
        ),
        Err(VlessError::Crypto(_))
    ));

    assert!(matches!(
        open_bundle(
            &sealed2,
            EphemeralKeypair::from_secret(kp_clone_secret),
            &user_hash,
            &verify_ring,
            1_700_009_999,
        ),
        Err(VlessError::Expired)
    ));

    let opened = open_bundle(&sealed, client_kp, &user_hash, &verify_ring, 1_700_000_100).unwrap();
    assert_eq!(opened, bundle);
}

#[test]
fn local_cache_roundtrip_and_isolation() {
    let bundle = sample_bundle();
    let user_a = hash_user_id("user-a");
    let user_b = hash_user_id("user-b");
    let dev_a = [0x11u8; 32];
    let dev_b = [0x22u8; 32];

    let blob = seal_local_cache(&bundle, &dev_a, &user_a).unwrap();
    let opened = open_local_cache(&blob, &dev_a, &user_a).unwrap();
    assert_eq!(opened, bundle);

    assert!(open_local_cache(&blob, &dev_b, &user_a).is_err());
    assert!(open_local_cache(&blob, &dev_a, &user_b).is_err());

    let mut bad = blob.clone();
    bad[10] ^= 0xff;
    assert!(open_local_cache(&bad, &dev_a, &user_a).is_err());
}
