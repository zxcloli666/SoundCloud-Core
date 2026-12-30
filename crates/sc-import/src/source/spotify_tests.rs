use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;

use super::{find_entity, parse, read_entity};
use crate::source::spotify_parse::{clean_token, to_track};

#[test]
fn parses_links_and_uris() {
    let id = "37i9dQZF1DXcBWIGoYBM5M";
    for input in [
        format!("https://open.spotify.com/playlist/{id}?si=abc"),
        format!("open.spotify.com/intl-ru/playlist/{id}"),
        format!("https://open.spotify.com/embed/playlist/{id}"),
        format!("spotify:playlist:{id}"),
    ] {
        let found = parse(&input).unwrap();
        assert_eq!((found.kind, found.id.as_str()), ("playlist", id), "{input}");
    }
    assert!(parse("https://open.spotify.com/user/abc").is_none());
    assert!(parse("https://example.com/playlist/37i9dQZF1DXcBWIGoYBM5M").is_none());
}

#[test]
fn reads_the_embed_page_data() {
    let html = r#"<html><script id="__NEXT_DATA__" type="application/json">{"props":{"pageProps":{"state":{"data":{"entity":{"name":"Mix","trackList":[{"title":"Gravity","subtitle":"Boris Brejcha","duration":215000},{"title":"Numb","subtitle":"Linkin Park","duration":185000}]}}}}}}</script></html>"#;
    let list = read_entity(&find_entity(html).unwrap(), "playlist");
    assert_eq!(list.title, "Mix");
    assert_eq!(list.tracks.len(), 2);
    assert_eq!(list.tracks[0].artist, "Boris Brejcha");
    assert_eq!(list.tracks[0].duration_ms, Some(215000));
    assert!(!list.partial);
}

#[test]
fn reads_base64_and_percent_encoded_embed_payloads() {
    let payload = r#"{"state":{"data":{"entity":{"name":"Encoded Mix","tracks":{"items":[{"track":{"name":"Porcelain","artists":[{"name":"Moby"}],"duration_ms":241000}}]}}}}}"#;
    let b64 = STANDARD.encode(payload);
    let html = format!(r#"<html><script id="initial-state">{b64}</script></html>"#);
    let list = read_entity(&find_entity(&html).unwrap(), "playlist");
    assert_eq!(list.title, "Encoded Mix");
    assert_eq!(list.tracks.len(), 1);
    assert_eq!(list.tracks[0].artist, "Moby");
    assert_eq!(list.tracks[0].title, "Porcelain");
    assert_eq!(list.tracks[0].duration_ms, Some(241_000));

    let pct = percent_encoding::utf8_percent_encode(payload, percent_encoding::NON_ALPHANUMERIC)
        .to_string();
    let pct_html = format!(r#"<html><script id="initial-state">{pct}</script></html>"#);
    let pct_list = read_entity(&find_entity(&pct_html).unwrap(), "playlist");
    assert_eq!(pct_list.title, "Encoded Mix");
    assert_eq!(pct_list.tracks.len(), 1);
}

#[test]
fn cleans_spotify_tokens() {
    assert_eq!(clean_token("  BQD_abc123  "), "BQD_abc123");
    assert_eq!(clean_token("Bearer BQD_abc123"), "BQD_abc123");
    assert_eq!(clean_token("bearer   BQD_abc123"), "BQD_abc123");
    assert_eq!(
        clean_token(
            "https://localhost/cb#access_token=BQD_abc123&token_type=Bearer&expires_in=3600"
        ),
        "BQD_abc123"
    );
    assert_eq!(
        clean_token("https://localhost/cb?access_token=BQD_abc123#done"),
        "BQD_abc123"
    );
    assert_eq!(clean_token("Bearer   "), "");
}

#[test]
fn maps_spotify_api_track_fields() {
    let track = to_track(&json!({
        "name": "One More Time",
        "duration_ms": 320_000,
        "artists": [{"name": "Daft Punk"}, {"name": "Romanthony"}]
    }))
    .unwrap();
    assert_eq!(track.artist, "Daft Punk, Romanthony");
    assert_eq!(track.title, "One More Time");
    assert_eq!(track.duration_ms, Some(320_000));
    assert!(to_track(&json!({"name": "  "})).is_none());
}
