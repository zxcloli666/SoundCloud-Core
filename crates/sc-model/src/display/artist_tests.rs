use serde_json::json;

use super::artist_display;
use super::fixture::{enriched, participant, track};
use crate::TrackAvailability;

#[test]
fn bare_track_is_pending_and_shows_the_uploader() {
    let display = artist_display(&track("Song", "Uploader", None));
    assert_eq!(display.primary, "Uploader");
    assert_eq!(display.uploader, None);
    assert!(!display.is_enriched);
    assert!(!display.verified);
    assert_eq!(display.confidence, None);
    assert!(display.pending);
    assert_eq!(display.upload_kind, None);
    assert_eq!(display.availability, TrackAvailability::Indexed);
}

#[test]
fn bare_track_without_uploader_has_an_empty_primary() {
    let display = artist_display(&track("Song", "", None));
    assert_eq!(display.primary, "");
    assert_eq!(display.uploader, None);
}

#[test]
fn enriched_track_shows_the_artist_and_the_uploader_beside_it() {
    let display = artist_display(&track(
        "Song",
        "Uploader",
        Some(enriched(("a1", "Real"), vec![])),
    ));
    assert_eq!(display.primary, "Real");
    assert_eq!(display.uploader.as_deref(), Some("Uploader"));
    assert!(display.is_enriched);
    assert!(display.verified);
    assert_eq!(display.confidence, Some(0.9));
    assert!(!display.pending);
    assert_eq!(display.upload_kind.as_deref(), Some("original"));
}

#[test]
fn uploader_is_hidden_when_it_is_already_an_artist() {
    let display = artist_display(&track(
        "Song",
        "real",
        Some(enriched(("a1", "Real"), vec![])),
    ));
    assert_eq!(display.uploader, None);
}

#[test]
fn uploader_is_hidden_unless_the_track_is_indexed() {
    for availability in ["wanted", "not_found"] {
        let mut enrichment = enriched(("a1", "Real"), vec![]);
        enrichment["availability"] = json!(availability);
        let display = artist_display(&track("Song", "Uploader", Some(enrichment)));
        assert_eq!(display.uploader, None, "{availability}");
    }
}

#[test]
fn pending_state_stays_pending_until_an_artist_is_known() {
    let enrichment = json!({ "state": "pending", "upload_kind": "unknown" });
    let display = artist_display(&track("Song", "Uploader", Some(enrichment)));
    assert!(display.pending);
    assert_eq!(display.upload_kind, None);

    let mut enrichment = enriched(("a1", "Real"), vec![]);
    enrichment["state"] = json!("pending");
    let display = artist_display(&track("Song", "Uploader", Some(enrichment)));
    assert!(!display.pending);
}

#[test]
fn enrichment_without_availability_counts_as_indexed_but_not_pending() {
    let enrichment = json!({ "state": "done", "upload_kind": "cover" });
    let display = artist_display(&track("Song", "Uploader", Some(enrichment)));
    assert_eq!(display.availability, TrackAvailability::Indexed);
    assert!(!display.pending);
    assert_eq!(display.upload_kind.as_deref(), Some("cover"));
}

#[test]
fn blank_primary_name_is_not_enriched() {
    let enrichment = enriched(("a1", "  "), vec![]);
    let display = artist_display(&track("Song", "Uploader", Some(enrichment)));
    assert!(!display.is_enriched);
}

#[test]
fn title_split_names_feed_the_primary_line() {
    let enrichment = enriched(("a1", "Main"), vec![participant("a2", "Guest", "featured")]);
    let display = artist_display(&track("Main, Friend - Song", "x", Some(enrichment)));
    assert_eq!(display.primary, "Main, Friend, Guest");
}
