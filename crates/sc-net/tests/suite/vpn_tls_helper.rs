use std::sync::Arc;

use ed25519_dalek::{Signer, SigningKey};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{RootCertStore, ServerConfig};

const OID_ED25519: &[u8] = &[0x06, 0x03, 0x2b, 0x65, 0x70];

pub fn build_test_tls_configs(dns_name: &str) -> (Arc<ServerConfig>, RootCertStore) {
    let (mut ca_seed, mut leaf_seed) = ([0u8; 32], [0u8; 32]);
    getrandom::fill(&mut ca_seed).unwrap();
    getrandom::fill(&mut leaf_seed).unwrap();
    let ca_sk = SigningKey::from_bytes(&ca_seed);
    let leaf_sk = SigningKey::from_bytes(&leaf_seed);
    let ca_cert = CertificateDer::from(ed_cert(
        &ca_sk,
        &ca_sk.verifying_key().to_bytes(),
        "Test CA",
        "Test CA",
        true,
        None,
    ));
    let leaf_cert = CertificateDer::from(ed_cert(
        &ca_sk,
        &leaf_sk.verifying_key().to_bytes(),
        "Test CA",
        dns_name,
        false,
        Some(dns_name),
    ));
    let pkcs8 = tlv(
        0x30,
        &[
            &tlv(0x02, &[0x00])[..],
            &tlv(0x30, OID_ED25519)[..],
            &tlv(0x04, &tlv(0x04, &leaf_seed))[..],
        ]
        .concat(),
    );
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8));
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(vec![leaf_cert, ca_cert.clone()], key)
        .unwrap();
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    let mut roots = RootCertStore::empty();
    roots.add(ca_cert).unwrap();
    (Arc::new(cfg), roots)
}

fn ed_cert(
    sk: &SigningKey,
    pk: &[u8; 32],
    issuer: &str,
    subject: &str,
    ca: bool,
    san: Option<&str>,
) -> Vec<u8> {
    let alg = tlv(0x30, OID_ED25519);
    let spki = tlv(0x30, &[&alg[..], &tlv(0x03, &[&[0x00][..], pk].concat())[..]].concat());
    let bc_inner = if ca { tlv(0x01, &[0xff]) } else { Vec::new() };
    let bc = tlv(0x30, &bc_inner);
    let mut exts = tlv(
        0x30,
        &[
            &tlv(0x06, &[0x55, 0x1d, 0x13])[..],
            &tlv(0x01, &[0xff])[..],
            &tlv(0x04, &bc)[..],
        ]
        .concat(),
    );
    if let Some(dns) = san {
        let san_val = tlv(0x04, &tlv(0x30, &tlv(0x82, dns.as_bytes())));
        exts.extend_from_slice(&tlv(
            0x30,
            &[&tlv(0x06, &[0x55, 0x1d, 0x11])[..], &san_val[..]].concat(),
        ));
    }
    let validity = tlv(
        0x30,
        &[
            &tlv(0x17, b"250101000000Z")[..],
            &tlv(0x17, b"350101000000Z")[..],
        ]
        .concat(),
    );
    let tbs = tlv(
        0x30,
        &[
            &tlv(0xa0, &tlv(0x02, &[0x02]))[..],
            &tlv(0x02, if ca { &[0x01] } else { &[0x02] })[..],
            &alg[..],
            &rdn(issuer)[..],
            &validity[..],
            &rdn(subject)[..],
            &spki[..],
            &tlv(0xa3, &tlv(0x30, &exts))[..],
        ]
        .concat(),
    );
    let sig = [&[0x00][..], &sk.sign(&tbs).to_bytes()].concat();
    tlv(0x30, &[&tbs[..], &alg[..], &tlv(0x03, &sig)[..]].concat())
}

fn rdn(cn: &str) -> Vec<u8> {
    tlv(
        0x30,
        &tlv(
            0x31,
            &tlv(
                0x30,
                &[
                    &tlv(0x06, &[0x55, 0x04, 0x03])[..],
                    &tlv(0x0c, cn.as_bytes())[..],
                ]
                .concat(),
            ),
        ),
    )
}

fn tlv(tag: u8, val: &[u8]) -> Vec<u8> {
    let mut out = vec![tag];
    if val.len() < 128 {
        out.push(val.len() as u8);
    } else if val.len() < 256 {
        out.push(0x81);
        out.push(val.len() as u8);
    } else {
        out.push(0x82);
        out.extend_from_slice(&(val.len() as u16).to_be_bytes());
    }
    out.extend_from_slice(val);
    out
}
