use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ed25519_dalek::{Signer, SigningKey};

use super::*;

pub const SERIAL: i64 = SERIAL_FLOOR + 1_800_000_000;

pub fn key(seed: u8) -> SigningKey {
    SigningKey::from_bytes(&[seed; 32])
}

pub fn keys(seed: u8) -> Keys {
    let public = STANDARD.encode(key(seed).verifying_key().to_bytes());
    Keys::parse(&format!("k1:{public}"))
}

pub fn sample(script: &str, hosts: &[&str]) -> Bundle {
    Bundle {
        contract: CONTRACT,
        serial: SERIAL,
        not_after: 2_000,
        kid: "k1".into(),
        entry: "bind".into(),
        flow: Flow::CardForm,
        allowed_hosts: hosts.iter().map(|host| host.to_string()).collect(),
        page_hosts: vec![],
        qr_hosts: vec![],
        script: script.into(),
        sig: String::new(),
    }
}

pub fn signed(mut bundle: Bundle, key: &SigningKey) -> Bundle {
    bundle.sig = STANDARD.encode(key.sign(&bundle.signing_input()).to_bytes());
    bundle
}

fn good() -> Bundle {
    signed(sample("return 1", &["proxy.example"]), &key(1))
}

#[test]
fn a_signed_bundle_passes() {
    assert_eq!(check(&good(), &keys(1), 1_000, SERIAL), Ok(()));
}

#[test]
fn a_foreign_key_is_refused() {
    assert_eq!(
        check(&good(), &keys(2), 1_000, 0),
        Err(Reject::BadSignature)
    );
}

#[test]
fn an_unknown_kid_is_refused() {
    let mut bundle = good();
    bundle.kid = "k9".into();
    assert_eq!(check(&bundle, &keys(1), 1_000, 0), Err(Reject::UnknownKey));
}

#[test]
fn an_expired_bundle_is_refused() {
    assert_eq!(check(&good(), &keys(1), 2_000, 0), Err(Reject::Expired));
    assert_eq!(check(&good(), &keys(1), 2_001, 0), Err(Reject::Expired));
}

#[test]
fn a_serial_below_the_highest_seen_is_refused() {
    assert_eq!(
        check(&good(), &keys(1), 1_000, SERIAL + 1),
        Err(Reject::OldSerial)
    );
    assert_eq!(check(&good(), &keys(1), 1_000, SERIAL), Ok(()));
}

#[test]
fn a_v1_serial_or_another_contract_is_refused_even_when_signed() {
    let mut low = sample("return 1", &["proxy.example"]);
    low.serial = 1_800_000_000;
    assert_eq!(
        check(&signed(low, &key(1)), &keys(1), 1_000, 0),
        Err(Reject::Contract)
    );
    let mut other = sample("return 1", &["proxy.example"]);
    other.contract = 4;
    assert_eq!(
        check(&signed(other, &key(1)), &keys(1), 1_000, 0),
        Err(Reject::Contract)
    );
    let mut v2_order = sample("return 1", &["proxy.example"]);
    v2_order.flow = Flow::Order;
    assert_eq!(
        check(&signed(v2_order, &key(1)), &keys(1), 1_000, 0),
        Err(Reject::Contract)
    );
    let mut v2_qr = sample("return 1", &["proxy.example"]);
    v2_qr.qr_hosts = vec!["sub.nspk.ru".into()];
    assert_eq!(
        check(&signed(v2_qr, &key(1)), &keys(1), 1_000, 0),
        Err(Reject::Contract)
    );
}

#[test]
fn contract_v3_signs_qr_hosts_and_order_flow() {
    let mut v3 = sample("return { state = 'pending' }", &["cispay.app"]);
    v3.contract = CONTRACT_V3;
    v3.entry = "cispay_sbp".into();
    v3.flow = Flow::Order;
    v3.page_hosts = vec!["cispay.app".into()];
    v3.qr_hosts = vec!["sub.nspk.ru".into(), "qr.nspk.ru".into()];
    let signed_v3 = signed(v3, &key(1));
    assert_eq!(check(&signed_v3, &keys(1), 1_000, 0), Ok(()));
    let mut tampered = signed_v3.clone();
    tampered.qr_hosts.push("evil.example".into());
    assert_eq!(
        check(&tampered, &keys(1), 1_000, 0),
        Err(Reject::BadSignature)
    );
    let mut bad_qr = signed_v3;
    bad_qr.qr_hosts = vec!["127.0.0.1".into()];
    assert_eq!(
        check(&signed(bad_qr, &key(1)), &keys(1), 1_000, 0),
        Err(Reject::BadHosts)
    );
}

#[test]
fn any_changed_field_breaks_the_signature() {
    let edits: [fn(&mut Bundle); 9] = [
        |b| b.script = "return 2".into(),
        |b| b.allowed_hosts.push("evil.example".into()),
        |b| b.page_hosts.push("evil.example".into()),
        |b| b.flow = Flow::Confirm,
        |b| b.serial += 1,
        |b| b.not_after = 9_999,
        |b| b.entry = "other".into(),
        |b| b.kid = "k2".into(),
        |b| b.sig.clear(),
    ];
    let both = Keys::parse(&format!(
        "k1:{},k2:{}",
        STANDARD.encode(key(1).verifying_key().to_bytes()),
        STANDARD.encode(key(1).verifying_key().to_bytes())
    ));
    for (at, edit) in edits.iter().enumerate() {
        let mut bundle = good();
        edit(&mut bundle);
        assert_eq!(
            check(&bundle, &both, 1_000, 0),
            Err(Reject::BadSignature),
            "edit {at}"
        );
    }
}

#[test]
fn field_boundaries_are_not_ambiguous() {
    let mut a = sample("s", &["c.example"]);
    a.entry = "ab".into();
    let mut b = sample("s", &["bc.example"]);
    b.entry = "a".into();
    assert_ne!(a.signing_input(), b.signing_input());
}

#[test]
fn a_garbage_signature_is_refused() {
    let mut bundle = good();
    bundle.sig = "not base64!".into();
    assert_eq!(
        check(&bundle, &keys(1), 1_000, 0),
        Err(Reject::BadSignature)
    );
    bundle.sig = STANDARD.encode([0u8; 10]);
    assert_eq!(
        check(&bundle, &keys(1), 1_000, 0),
        Err(Reject::BadSignature)
    );
}

#[test]
fn empty_host_lists_are_fine_but_bad_hosts_are_refused_even_when_signed() {
    let empty = signed(sample("return 1", &[]), &key(1));
    assert_eq!(check(&empty, &keys(1), 1_000, 0), Ok(()));
    for hosts in [
        vec!["10.0.0.1"],
        vec!["localhost"],
        vec!["a.example", "127.0.0.1"],
    ] {
        let bundle = signed(sample("return 1", &hosts), &key(1));
        assert_eq!(
            check(&bundle, &keys(1), 1_000, 0),
            Err(Reject::BadHosts),
            "{hosts:?}"
        );
        let mut pages = sample("return 1", &[]);
        pages.page_hosts = hosts.iter().map(|host| host.to_string()).collect();
        assert_eq!(
            check(&signed(pages, &key(1)), &keys(1), 1_000, 0),
            Err(Reject::BadHosts),
            "{hosts:?}"
        );
    }
}

#[test]
fn an_entry_is_a_short_plain_name() {
    for entry in ["", "../x", "Bind", &"a".repeat(33)] {
        let mut bundle = sample("return 1", &[]);
        bundle.entry = entry.into();
        assert_eq!(
            check(&signed(bundle, &key(1)), &keys(1), 1_000, 0),
            Err(Reject::Entry),
            "{entry}"
        );
    }
}

#[test]
fn two_keys_are_read_from_the_csv_and_garbage_is_skipped() {
    let first = STANDARD.encode(key(3).verifying_key().to_bytes());
    let second = STANDARD.encode(key(4).verifying_key().to_bytes());
    let parsed = Keys::parse(&format!("old:{first}, bad, new:{second},x:!!"));
    assert!(parsed.find("old").is_some());
    assert!(parsed.find("new").is_some());
    assert!(parsed.find("x").is_none());
    assert!(Keys::parse("").is_empty());
}

#[test]
fn the_rotation_key_signs_too() {
    let first = STANDARD.encode(key(3).verifying_key().to_bytes());
    let second = STANDARD.encode(key(4).verifying_key().to_bytes());
    let keys = Keys::parse(&format!("old:{first},new:{second}"));
    let mut bundle = sample("return 1", &["a.example"]);
    bundle.kid = "new".into();
    let bundle = signed(bundle, &key(4));
    assert_eq!(check(&bundle, &keys, 1_000, 0), Ok(()));
}
