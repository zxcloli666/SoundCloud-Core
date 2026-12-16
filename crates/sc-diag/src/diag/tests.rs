use std::path::Path;

use serde_json::json;

use super::{Bundle, CONTRACT_PATH, render_diag_contract};

fn sample() -> Bundle {
    serde_json::from_value(json!({
        "kind": "scd-diagnostics",
        "v": 1,
        "at": "2026-10-29T10:00:00.000Z",
        "app": { "version": "8.4.25", "os": "windows", "os_version": "10.0.22631", "arch": "x86_64", "install": "nsis", "locale": "ru", "id": "a1b2c3d4e5f6" },
        "session": { "uptime_s": 3600, "logged_in": true, "premium": false, "quality": "hq", "route": { "main": "relay:r2", "star": "direct" } },
        "trigger": { "kind": "manual", "error": null },
        "attempts": [{ "at": "2026-10-29T10:00:00.000Z", "trace": "4bf92f3577b3da6a3ce929d0e0e4736f", "span": "00f067aa0ba902b7", "debug": true, "service": "stream", "method": "GET", "path": "/stream/soundcloud:tracks:123?quality=hq", "hop": "r2", "status": 0, "ms": 10012, "error": "connect timeout after 10s", "bytes": 0 }],
        "errors": [{ "at": "2026-10-29T10:00:00.000Z", "kind": "render", "message": "boom", "stack": null, "component_stack": null, "trace": null, "fingerprint": "0123456789abcdef", "count": 1, "context": { "route": "/library" } }],
        "netcheck": null,
        "log_tail": ["a line"]
    }))
    .expect("the sample parses")
}

#[test]
fn the_exported_file_is_what_the_crate_generates() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(CONTRACT_PATH);
    let on_disk = std::fs::read_to_string(&path).unwrap_or_default();

    assert!(
        on_disk == render_diag_contract(),
        "{} drifted from sc-diag; regenerate it with `cargo run --bin export-diag-contract`",
        path.display()
    );
}

#[test]
fn the_sample_bundle_passes_the_caps() {
    assert_eq!(sample().check(), Ok(()));
}

#[test]
fn an_unknown_field_is_refused() {
    let mut value = serde_json::to_value(sample()).expect("serializes");
    value["extra"] = json!(1);

    assert!(serde_json::from_value::<Bundle>(value).is_err());
}

#[test]
fn a_long_message_is_refused() {
    let mut bundle = sample();
    bundle.errors[0].message = "x".repeat(2001);

    assert!(bundle.check().is_err());
}

#[test]
fn a_non_hex_trace_is_refused() {
    let mut bundle = sample();
    bundle.attempts[0].trace = "4bf92f3577b3da6a:3ce929d0e0e4736f".to_owned();

    assert!(bundle.check().is_err());
}

#[test]
fn too_many_context_keys_are_refused() {
    let mut bundle = sample();
    for index in 0..11 {
        bundle.errors[0]
            .context
            .insert(format!("k{index}"), "v".to_owned());
    }

    assert!(bundle.check().is_err());
}

#[test]
fn a_hop_outside_the_pattern_is_refused() {
    for bad in ["sc-call1 10.1.2.3", "r", "rx", "r1 ", "relays", "", "P2"] {
        let mut bundle = sample();
        bundle.attempts[0].hop = bad.to_owned();

        assert!(bundle.check().is_err(), "{bad}");
    }
    for good in ["direct", "relay", "pro", "r2", "p10"] {
        let mut bundle = sample();
        bundle.attempts[0].hop = good.to_owned();

        assert_eq!(bundle.check(), Ok(()), "{good}");
    }
}

#[test]
fn a_timestamp_that_is_not_rfc3339_is_refused() {
    for bad in [
        "10.9.8.7 sc-worker1 2026-10-29T10:00:30Z",
        "2026-10-29",
        "yesterday",
    ] {
        let mut bundle = sample();
        bundle.at = bad.to_owned();
        assert!(bundle.check().is_err(), "{bad}");

        let mut bundle = sample();
        bundle.attempts[0].at = bad.to_owned();
        assert!(bundle.check().is_err(), "{bad}");

        let mut bundle = sample();
        bundle.errors[0].at = bad.to_owned();
        assert!(bundle.check().is_err(), "{bad}");
    }
}

#[test]
fn a_method_outside_the_fixed_set_is_refused() {
    let mut bundle = sample();
    bundle.attempts[0].method = "FETCH".to_owned();

    assert!(bundle.check().is_err());
}
