use serde_json::json;

use super::super::vk_parse::{clean_token, is_access_denied, is_auth_error, to_playlist, to_track};

#[test]
fn cleans_vk_tokens() {
    assert_eq!(clean_token("  vk1.a.secret_123  "), "vk1.a.secret_123");
    assert_eq!(clean_token("Bearer vk1.a.secret_123"), "vk1.a.secret_123");
    assert_eq!(
        clean_token(
            "https://oauth.vk.com/blank.html#access_token=vk1.a.secret_123&expires_in=0&user_id=777"
        ),
        "vk1.a.secret_123"
    );
    assert_eq!(clean_token("\"vk1.a.quoted\""), "vk1.a.quoted");
    assert_eq!(clean_token("   "), "");
}

#[test]
fn maps_vk_track_and_subtitle() {
    let track = to_track(&json!({
        "artist": "Boris Brejcha",
        "title": "Gravity",
        "subtitle": "Edit",
        "duration": 215
    }))
    .unwrap();
    assert_eq!(track.artist, "Boris Brejcha");
    assert_eq!(track.title, "Gravity (Edit)");
    assert_eq!(track.duration_ms, Some(215_000));

    let same = to_track(&json!({
        "artist": "Moby",
        "title": "Porcelain (Live)",
        "subtitle": "live",
        "duration": 0
    }))
    .unwrap();
    assert_eq!(same.title, "Porcelain (Live)");
    assert_eq!(same.duration_ms, None);
    assert!(to_track(&json!({"artist": "", "title": ""})).is_none());
}

#[test]
fn maps_vk_playlist_fields() {
    let pl = to_playlist(&json!({
        "id": 42,
        "owner_id": -2000123456,
        "title": "Night Drive",
        "count": 37,
        "access_key": "deadbeef123",
        "photo": { "photo_300": "https://img/300.jpg" }
    }))
    .unwrap();
    assert_eq!(pl.id, 42);
    assert_eq!(pl.owner_id, -2000123456);
    assert_eq!(pl.title, "Night Drive");
    assert_eq!(pl.track_count, 37);
    assert_eq!(pl.access_key.as_deref(), Some("deadbeef123"));
    assert_eq!(pl.artwork_url.as_deref(), Some("https://img/300.jpg"));
}

#[test]
fn classifies_vk_auth_and_access_errors() {
    for code in [5, 27, 28, 1105, 1114, 1116, 1117] {
        assert!(is_auth_error(code), "expected auth error for {code}");
    }
    for code in [15, 30, 201, 203] {
        assert!(is_access_denied(code), "expected access denied for {code}");
    }
    assert!(!is_auth_error(6));
    assert!(!is_access_denied(6));
}
