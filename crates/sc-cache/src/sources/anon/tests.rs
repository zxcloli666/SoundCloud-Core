use std::time::Duration;

use super::Anon;
use super::budget::ResolveBudget;
use super::wire::{
    Transcoding, TranscodingFormat, client_id_from_hydration, ranked_transcodings,
    transcoding_target,
};

const PROGRESSIVE_URL: &str =
    "https://api-v2.soundcloud.com/media/soundcloud:tracks:2028682452/1dc4586b/stream/progressive";

fn transcoding(url: &str, preset: &str, protocol: &str, snipped: bool) -> Transcoding {
    Transcoding {
        url: url.to_string(),
        preset: Some(preset.to_string()),
        snipped: Some(snipped),
        format: Some(TranscodingFormat {
            protocol: Some(protocol.to_string()),
        }),
    }
}

#[tokio::test]
async fn a_stalled_resolve_spends_the_whole_budget_and_stops_the_next_one() {
    let mut budget = ResolveBudget {
        left: Duration::from_millis(50),
    };
    let stalled = budget
        .spend(std::future::pending::<Result<(), String>>())
        .await;
    assert!(stalled.is_err());
    assert!(budget.is_spent());
    assert!(budget.spend(async { Ok(()) }).await.is_err());
}

#[test]
fn transcoding_target_includes_track_authorization() {
    assert_eq!(
        transcoding_target(PROGRESSIVE_URL, "CID", Some("AUTH")),
        format!("{PROGRESSIVE_URL}?client_id=CID&track_authorization=AUTH"),
    );
    assert_eq!(
        transcoding_target(PROGRESSIVE_URL, "CID", None),
        format!("{PROGRESSIVE_URL}?client_id=CID"),
    );
    assert_eq!(
        transcoding_target(PROGRESSIVE_URL, "CID", Some("")),
        transcoding_target(PROGRESSIVE_URL, "CID", None),
    );
    assert_eq!(
        transcoding_target("https://x/stream/progressive?foo=1", "CID", Some("A")),
        "https://x/stream/progressive?foo=1&client_id=CID&track_authorization=A",
    );
}

#[test]
fn previews_snippets_and_encrypted_streams_are_never_ranked() {
    let all = [
        transcoding("https://a/preview/x", "mp3_1_0", "progressive", false),
        transcoding("https://a/snip", "mp3_1_0", "progressive", true),
        transcoding("https://a/enc", "aac_160k", "encrypted-hls", false),
        transcoding("https://a/ok", "aac_160k", "hls", false),
    ];
    let ranked = ranked_transcodings(&all);
    assert_eq!(ranked.len(), 1);
    assert_eq!(ranked[0].url, "https://a/ok");
}

#[test]
fn progressive_goes_first_then_hls_each_by_preset_order() {
    let all = [
        transcoding("https://a/hls-aac", "aac_160k", "hls", false),
        transcoding("https://a/hls-mp3", "mp3_1_0", "hls", false),
        transcoding("https://a/prog-opus", "opus_0_0", "progressive", false),
        transcoding("https://a/prog-mp3", "mp3_1_0", "progressive", false),
        transcoding("https://a/prog-odd", "odd", "progressive", false),
    ];
    let urls: Vec<&str> = ranked_transcodings(&all)
        .into_iter()
        .map(|item| item.url.as_str())
        .collect();
    assert_eq!(
        urls,
        [
            "https://a/prog-mp3",
            "https://a/prog-opus",
            "https://a/prog-odd",
            "https://a/hls-mp3",
            "https://a/hls-aac",
        ]
    );
}

#[test]
fn the_client_id_is_read_from_the_hydration_blob() {
    let html = r#"<script>window.__sc_hydration = [{"hydratable": "apiClient", "data": {"id": "abc123", "x": 1}}]</script>"#;
    assert_eq!(client_id_from_hydration(html).as_deref(), Some("abc123"));
    assert_eq!(client_id_from_hydration("<html></html>"), None);
}

#[tokio::test]
async fn three_failures_in_a_row_open_the_circuit_and_a_success_closes_it() {
    let dir = tempfile::tempdir().unwrap();
    let anon = Anon::new(sc_api::testing::net(dir.path()));
    anon.note_failure();
    anon.note_failure();
    assert!(!anon.in_cooldown());
    anon.note_failure();
    assert!(anon.in_cooldown());
    assert_eq!(
        anon.get_stream("soundcloud:tracks:1", &|_| {}).await,
        Ok(None)
    );
    anon.note_success();
    assert!(!anon.in_cooldown());
}
