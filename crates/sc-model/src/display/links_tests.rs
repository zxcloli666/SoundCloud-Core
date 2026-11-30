use super::fixture::{enriched, participant, track};
use super::{album_target, artist_link_items, artist_target, participants};

#[test]
fn names_link_to_their_artist_pages() {
    let enrichment = enriched(
        ("a 1", "Main"),
        vec![participant("a2", "Guest", "featured")],
    );
    let items = artist_link_items(&track("Song", "Uploader", Some(enrichment)));
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].name, "Main");
    assert_eq!(items[0].target.as_deref(), Some("/artist/a%201"));
    assert_eq!(items[1].target.as_deref(), Some("/artist/a2"));
}

#[test]
fn the_uploader_links_to_the_user_page() {
    let items = artist_link_items(&track("Song", "Uploader", None));
    assert_eq!(
        items[0].target.as_deref(),
        Some("/user/soundcloud%3Ausers%3A9")
    );
}

#[test]
fn split_name_pieces_link_through_the_full_name() {
    let enrichment = enriched(("a1", "Tyler, The Creator"), vec![]);
    let items = artist_link_items(&track("Tyler - Song", "x", Some(enrichment)));
    assert_eq!(items[0].name, "Tyler");
    assert_eq!(items[0].target.as_deref(), Some("/artist/a1"));
}

#[test]
fn unmatched_names_are_plain_text() {
    let enrichment = enriched(("a1", "Main"), vec![]);
    let items = artist_link_items(&track("Main, Stranger - Song", "x", Some(enrichment)));
    assert_eq!(items[1].name, "Stranger");
    assert_eq!(items[1].target, None);
}

#[test]
fn artists_without_an_id_do_not_link() {
    let enrichment = enriched(("", "Main"), vec![]);
    let items = artist_link_items(&track("Song", "Uploader", Some(enrichment)));
    assert_eq!(items[0].name, "Main");
    assert_eq!(items[0].target, None);
}

#[test]
fn first_registered_target_wins_for_equal_names() {
    let enrichment = enriched(("a1", "Same"), vec![]);
    let items = artist_link_items(&track("Song", "same", Some(enrichment)));
    assert_eq!(items[0].target.as_deref(), Some("/artist/a1"));
}

#[test]
fn artist_target_prefers_a_linked_name_then_the_uploader() {
    let enrichment = enriched(("a1", "Main"), vec![]);
    assert_eq!(
        artist_target(&track("Song", "U", Some(enrichment))).as_deref(),
        Some("/artist/a1")
    );
    let enrichment = enriched(("", "Main"), vec![]);
    assert_eq!(
        artist_target(&track("Song", "U", Some(enrichment))).as_deref(),
        Some("/user/soundcloud%3Ausers%3A9")
    );
}

#[test]
fn album_target_needs_an_album_id() {
    let mut enrichment = enriched(("a1", "Main"), vec![]);
    assert_eq!(
        album_target(&track("Song", "U", Some(enrichment.clone()))),
        None
    );
    enrichment["album"] = serde_json::json!({ "id": "al/1", "title": "T", "type": "album" });
    assert_eq!(
        album_target(&track("Song", "U", Some(enrichment))).as_deref(),
        Some("/album/al%2F1")
    );
}

#[test]
fn participants_group_by_role() {
    let enrichment = enriched(
        ("a1", "Main"),
        vec![
            participant("a2", "Guest", "featured"),
            participant("a3", "Remixer", "remixer"),
            participant("a4", "Beat", "producer"),
            participant("a5", "Co", "primary"),
        ],
    );
    let track = track("Song", "U", Some(enrichment));
    let all = participants(&track, &["featured", "remixer", "producer"]).unwrap();
    assert_eq!(all.featured[0].name, "Guest");
    assert_eq!(all.remixers[0].name, "Remixer");
    assert_eq!(all.producers[0].name, "Beat");
    let only = participants(&track, &["producer"]).unwrap();
    assert!(only.featured.is_empty() && only.remixers.is_empty());
    assert_eq!(only.producers.len(), 1);
    assert_eq!(participants(&track, &["primary"]), None);
    assert_eq!(participants(&track, &[]), None);
}

#[test]
fn participants_of_a_bare_track_are_none() {
    assert_eq!(participants(&track("Song", "U", None), &["featured"]), None);
}
