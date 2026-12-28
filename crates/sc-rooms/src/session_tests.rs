use sc_model::UserProfile;
use serde_json::json;

use super::profile_bare_id;

fn profile(id: i64, urn: &str) -> UserProfile {
    serde_json::from_value(json!({
        "id": id,
        "urn": urn,
        "username": "tester",
    }))
    .unwrap()
}

#[test]
fn profile_bare_id_extracts_soundcloud_and_native_ids() {
    let sc = profile(1_053_353_218, "soundcloud:users:1053353218");
    assert_eq!(profile_bare_id(&sc).as_deref(), Some("1053353218"));

    let native = profile(797_234_056_932_213, "scd:users:scd_797234056932213");
    assert_eq!(
        profile_bare_id(&native).as_deref(),
        Some("scd_797234056932213")
    );
}

#[test]
fn profile_bare_id_falls_back_to_numeric_id_only_without_urn_segment() {
    assert_eq!(profile_bare_id(&profile(42, "")).as_deref(), Some("42"));
    assert_eq!(
        profile_bare_id(&profile(42, "soundcloud:users:")).as_deref(),
        Some("42")
    );
    assert_eq!(profile_bare_id(&profile(0, "")), None);
}
