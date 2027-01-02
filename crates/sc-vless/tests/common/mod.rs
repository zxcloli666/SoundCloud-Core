use std::sync::Arc;

use ed25519_dalek::{Signer, SigningKey};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{RootCertStore, ServerConfig};

const OID_ED25519: &[u8] = &[0x06, 0x03, 0x2b, 0x65, 0x70];

pub fn build_test_tls_configs(dns_name: &str) -> (Arc<ServerConfig>, RootCertStore) {
    let mut ca_seed = [0u8; 32];
    let mut leaf_seed = [0u8; 32];
    getrandom::fill(&mut ca_seed).expect("ca seed");
    getrandom::fill(&mut leaf_seed).expect("leaf seed");

    let ca_sk = SigningKey::from_bytes(&ca_seed);
    let ca_pk = ca_sk.verifying_key().to_bytes();
    let leaf_sk = SigningKey::from_bytes(&leaf_seed);
    let leaf_pk = leaf_sk.verifying_key().to_bytes();

    let ca_der = build_ed25519_cert(&ca_sk, &ca_pk, "Test Root CA", "Test Root CA", true, None);
    let leaf_der = build_ed25519_cert(
        &ca_sk,
        &leaf_pk,
        "Test Root CA",
        dns_name,
        false,
        Some(dns_name),
    );
    let leaf_pkcs8 = build_ed25519_pkcs8(&leaf_seed);

    let ca_cert = CertificateDer::from(ca_der);
    let leaf_cert = CertificateDer::from(leaf_der);
    let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(leaf_pkcs8));

    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut server_cfg = ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("tls versions")
        .with_no_client_auth()
        .with_single_cert(vec![leaf_cert, ca_cert.clone()], key)
        .expect("server cert");
    server_cfg.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];

    let mut roots = RootCertStore::empty();
    roots.add(ca_cert).expect("add root ca");
    (Arc::new(server_cfg), roots)
}

fn build_ed25519_pkcs8(seed: &[u8; 32]) -> Vec<u8> {
    let version = der_tlv(0x02, &[0x00]);
    let alg = der_tlv(0x30, OID_ED25519);
    let inner_key = der_tlv(0x04, seed);
    let priv_key = der_tlv(0x04, &inner_key);
    der_tlv(0x30, &[&version[..], &alg[..], &priv_key[..]].concat())
}

fn build_ed25519_cert(
    issuer_sk: &SigningKey,
    subject_pk: &[u8; 32],
    issuer_cn: &str,
    subject_cn: &str,
    is_ca: bool,
    san_dns: Option<&str>,
) -> Vec<u8> {
    let version = der_tlv(0xa0, &der_tlv(0x02, &[0x02]));
    let serial = der_tlv(0x02, if is_ca { &[0x01] } else { &[0x02] });
    let alg_id = der_tlv(0x30, OID_ED25519);

    let issuer = cn_rdn(issuer_cn);
    let subject = cn_rdn(subject_cn);
    let validity = der_tlv(
        0x30,
        &[
            &der_tlv(0x17, b"250101000000Z")[..],
            &der_tlv(0x17, b"350101000000Z")[..],
        ]
        .concat(),
    );
    let mut spki_bits = Vec::with_capacity(33);
    spki_bits.push(0x00);
    spki_bits.extend_from_slice(subject_pk);
    let spki = der_tlv(0x30, &[&alg_id[..], &der_tlv(0x03, &spki_bits)[..]].concat());

    let mut ext_list = Vec::new();
    let bc_inner = if is_ca {
        der_tlv(0x30, &der_tlv(0x01, &[0xff]))
    } else {
        der_tlv(0x30, &[])
    };
    ext_list.extend_from_slice(&der_tlv(
        0x30,
        &[
            &der_tlv(0x06, &[0x55, 0x1d, 0x13])[..],
            &der_tlv(0x01, &[0xff])[..],
            &der_tlv(0x04, &bc_inner)[..],
        ]
        .concat(),
    ));

    if let Some(dns) = san_dns {
        let san_val = der_tlv(0x04, &der_tlv(0x30, &der_tlv(0x82, dns.as_bytes())));
        ext_list.extend_from_slice(&der_tlv(
            0x30,
            &[&der_tlv(0x06, &[0x55, 0x1d, 0x11])[..], &san_val[..]].concat(),
        ));
    }

    let exts = der_tlv(0xa3, &der_tlv(0x30, &ext_list));

    let tbs = der_tlv(
        0x30,
        &[
            &version[..],
            &serial[..],
            &alg_id[..],
            &issuer[..],
            &validity[..],
            &subject[..],
            &spki[..],
            &exts[..],
        ]
        .concat(),
    );

    let sig = issuer_sk.sign(&tbs).to_bytes();
    let mut sig_bits = Vec::with_capacity(65);
    sig_bits.push(0x00);
    sig_bits.extend_from_slice(&sig);
    let sig_val = der_tlv(0x03, &sig_bits);

    der_tlv(0x30, &[&tbs[..], &alg_id[..], &sig_val[..]].concat())
}

fn cn_rdn(cn: &str) -> Vec<u8> {
    der_tlv(
        0x30,
        &der_tlv(
            0x31,
            &der_tlv(
                0x30,
                &[
                    &der_tlv(0x06, &[0x55, 0x04, 0x03])[..],
                    &der_tlv(0x0c, cn.as_bytes())[..],
                ]
                .concat(),
            ),
        ),
    )
}

fn der_tlv(tag: u8, val: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + val.len());
    out.push(tag);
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
