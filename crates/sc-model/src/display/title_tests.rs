use super::fixture::{enriched, participant, track};
use super::{co_primary_names, dedupe_by_fold, display_title, featured_names, track_display};

fn names(track: &crate::Track) -> Vec<String> {
    track_display(track).artist_names
}

#[test]
fn plain_title_takes_the_uploader_as_artist() {
    let display = track_display(&track("Song", "Uploader", None));
    assert_eq!(display.title, "Song");
    assert_eq!(display.artist_names, ["Uploader"]);
    assert_eq!(display.artist_line, "Uploader");
    assert!(!display.from_title_split);
}

#[test]
fn no_uploader_and_no_enrichment_means_no_artists() {
    let display = track_display(&track("Song", "  ", None));
    assert!(display.artist_names.is_empty());
    assert_eq!(display.artist_line, "");
}

#[test]
fn enriched_primary_and_co_primary_replace_the_uploader() {
    let enrichment = enriched(
        ("a1", "Main"),
        vec![
            participant("a2", "Partner", "primary"),
            participant("a3", "Guest", "featured"),
        ],
    );
    let display = track_display(&track("Song", "Uploader", Some(enrichment)));
    assert_eq!(display.artist_names, ["Main", "Partner", "Guest"]);
    assert_eq!(display.artist_line, "Main, Partner, Guest");
}

#[test]
fn dash_split_needs_a_known_name_on_the_left() {
    let enrichment = enriched(("a1", "МОКЕРИ"), vec![]);
    let display = track_display(&track("МОКЕРИ, Psychosis - kill", "x", Some(enrichment)));
    assert_eq!(display.title, "kill");
    assert_eq!(display.artist_names, ["МОКЕРИ", "Psychosis"]);
    assert!(display.from_title_split);
}

#[test]
fn dash_split_with_only_the_uploader_needs_every_name_known() {
    let display = track_display(&track("Uploader - Song", "Uploader", None));
    assert_eq!(display.title, "Song");
    assert_eq!(display.artist_names, ["Uploader"]);
    assert!(display.from_title_split);

    let display = track_display(&track("Uploader, friends - subscribe", "Uploader", None));
    assert_eq!(display.title, "Uploader, friends - subscribe");
    assert!(!display.from_title_split);
}

#[test]
fn unknown_left_side_is_not_split() {
    let display = track_display(&track("Someone - Song", "Uploader", None));
    assert_eq!(display.title, "Someone - Song");
    assert_eq!(display.artist_names, ["Uploader"]);
}

#[test]
fn every_dash_variant_splits() {
    for sep in [" - ", " — ", " – ", " -- ", " ‒ ", " − ", " ─ "] {
        let title = format!("Uploader{sep}Song");
        let display = track_display(&track(&title, "Uploader", None));
        assert_eq!(display.title, "Song", "{sep:?}");
        assert!(display.from_title_split, "{sep:?}");
    }
}

#[test]
fn glued_known_names_stay_whole() {
    let enrichment = enriched(("a1", "Tyler, The Creator"), vec![]);
    let display = track_display(&track(
        "Tyler, The Creator - Earfquake",
        "x",
        Some(enrichment),
    ));
    assert_eq!(display.title, "Earfquake");
    assert_eq!(display.artist_names, ["Tyler, The Creator"]);
}

#[test]
fn too_many_names_on_the_left_is_not_an_author_list() {
    let enrichment = enriched(("a1", "A"), vec![]);
    let display = track_display(&track("A, b, c, d, e, f, g - Song", "x", Some(enrichment)));
    assert!(!display.from_title_split);
    assert_eq!(display.title, "A, b, c, d, e, f, g - Song");
    let display = track_display(&track(
        "A, b, c, d, e, f - Song",
        "x",
        Some(enriched(("a1", "A"), vec![])),
    ));
    assert!(display.from_title_split);
    assert_eq!(display.title, "Song");
}

#[test]
fn reversed_markup_is_read_when_the_right_side_is_fully_known() {
    let enrichment = enriched(
        ("a1", "Artist"),
        vec![participant("a2", "Other", "primary")],
    );
    let display = track_display(&track("Song - Artist & Other", "x", Some(enrichment)));
    assert_eq!(display.title, "Song");
    assert_eq!(display.artist_names, ["Artist", "Other"]);
    assert!(display.from_title_split);
}

#[test]
fn reversed_markup_strips_role_tags_from_the_artists() {
    let enrichment = enriched(("a1", "Artist"), vec![]);
    let display = track_display(&track("Song - Artist (feat. Guest)", "x", Some(enrichment)));
    assert_eq!(display.title, "Song");
    assert_eq!(display.artist_names, ["Artist"]);
}

#[test]
fn reversed_markup_with_an_unknown_right_side_is_left_alone() {
    let enrichment = enriched(("a1", "Artist"), vec![]);
    let display = track_display(&track("Song - Nobody", "x", Some(enrichment)));
    assert_eq!(display.title, "Song - Nobody");
    assert_eq!(display.artist_names, ["Artist"]);
}

#[test]
fn bare_hyphen_splits_only_on_a_known_left_name() {
    let display = track_display(&track("Уннв-Без даты", "Уннв", None));
    assert_eq!(display.title, "Без даты");
    assert_eq!(display.artist_names, ["Уннв"]);

    let display = track_display(&track("x-ray", "Uploader", None));
    assert_eq!(display.title, "x-ray");

    let display = track_display(&track("Uploader--Song", "Uploader", None));
    assert_eq!(display.title, "Uploader--Song");
}

#[test]
fn bare_hyphen_at_the_end_does_not_split() {
    let display = track_display(&track("Uploader-", "Uploader", None));
    assert_eq!(display.title, "Uploader-");
}

#[test]
fn noise_tags_leave_the_title() {
    let display = track_display(&track("Song (Official Video)", "U", None));
    assert_eq!(display.title, "Song");
}

#[test]
fn transcription_in_parens_leaves_the_title() {
    let display = track_display(&track("МОКЕРИ (moxckery)", "U", None));
    assert_eq!(display.title, "МОКЕРИ");
}

#[test]
fn role_tags_are_dropped_from_the_author_side_only() {
    let display = track_display(&track(
        "Uploader (feat. B) - Song (Remix)",
        "Uploader",
        None,
    ));
    assert_eq!(display.title, "Song (Remix)");
    assert_eq!(display.artist_names, ["Uploader"]);
}

#[test]
fn featured_artists_are_appended_after_the_split_authors() {
    let enrichment = enriched(("a1", "Main"), vec![participant("a2", "Guest", "featured")]);
    let display = track_display(&track("Main - Song", "x", Some(enrichment)));
    assert_eq!(display.artist_names, ["Main", "Guest"]);
}

#[test]
fn featured_artist_already_in_the_list_is_not_repeated() {
    let enrichment = enriched(("a1", "Main"), vec![participant("a2", "main", "featured")]);
    assert_eq!(names(&track("Song", "x", Some(enrichment))), ["Main"]);
}

#[test]
fn empty_right_side_is_skipped() {
    let display = track_display(&track("Uploader - ", "Uploader", None));
    assert_eq!(display.title, "Uploader -");
    assert!(!display.from_title_split);
}

#[test]
fn separator_at_the_very_start_is_skipped() {
    let display = track_display(&track(" - Song", "Uploader", None));
    assert!(!display.from_title_split);
}

#[test]
fn display_title_is_the_split_title() {
    assert_eq!(
        display_title(&track("Uploader - Song", "Uploader", None)),
        "Song"
    );
}

#[test]
fn co_primary_and_featured_lists_read_participants() {
    let enrichment = enriched(
        ("a1", "Main"),
        vec![
            participant("a2", "Co", "primary"),
            participant("a3", "Guest", "featured"),
            participant("a4", "Beat", "producer"),
        ],
    );
    let track = track("Song", "x", Some(enrichment));
    assert_eq!(co_primary_names(&track), ["Co"]);
    assert_eq!(featured_names(&track), ["Guest"]);
}

#[test]
fn dedupe_keeps_first_spelling_and_drops_empty_keys() {
    let input = ["Ke$ha", "kesha", "", "!!", "A$AP", "asap"]
        .map(String::from)
        .to_vec();
    assert_eq!(dedupe_by_fold(input), ["Ke$ha", "A$AP"]);
}
