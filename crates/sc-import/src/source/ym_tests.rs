use serde_json::json;

use super::{clean_token, newest_first, to_track};

#[test]
fn orders_likes_from_newest_to_oldest() {
    let tracks = vec![
        json!({"id": 1, "timestamp": "2021-03-01T10:00:00+00:00"}),
        json!({"id": "3", "timestamp": "2024-01-05T09:00:00+03:00"}),
        json!({"id": 2, "timestamp": "2022-07-12T18:30:00+00:00"}),
    ];
    assert_eq!(newest_first(&tracks), vec!["3", "2", "1"]);
}

#[test]
fn keeps_api_order_without_timestamps() {
    let tracks = vec![
        json!({"id": 5, "timestamp": "2021-03-01T10:00:00+00:00"}),
        json!({"id": 4}),
        json!({"id": "9:77", "timestamp": "2024-01-05T09:00:00+00:00"}),
    ];
    assert_eq!(newest_first(&tracks), vec!["5", "4", "9"]);
}

#[test]
fn track_gets_version_and_first_artist() {
    let track = to_track(&json!({
        "title": "Gravity",
        "version": "Remix",
        "durationMs": 215000,
        "artists": [{"name": "Boris"}, {"name": "Other"}]
    }))
    .unwrap();
    assert_eq!(track.title, "Gravity (Remix)");
    assert_eq!(track.artist, "Boris");
    assert_eq!(track.duration_ms, Some(215000));
    assert!(to_track(&json!({"id": 1})).is_none());
}

#[test]
fn token_is_taken_from_a_pasted_address() {
    assert_eq!(
        clean_token("https://music.yandex.ru/#access_token=y0_abc&token_type=bearer"),
        "y0_abc"
    );
    assert_eq!(clean_token("  y0_abc "), "y0_abc");
}
