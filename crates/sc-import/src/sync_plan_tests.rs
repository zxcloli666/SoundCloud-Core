use std::collections::HashSet;

use crate::config::Timing;
use crate::source::ExtTrack;
use crate::sync_plan::{
    ChunkSlot, Ledger, appendable, backoff_ms, fresh, key, plan_append, reconcile, syncable,
};
use crate::types::ImportRequest;

fn track(artist: &str, title: &str) -> ExtTrack {
    ExtTrack {
        artist: artist.into(),
        title: title.into(),
        duration_ms: None,
    }
}

fn set(items: &[&str]) -> HashSet<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn urns(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn ledger(added: &[&str], latest: &[&str], removed: &[&str]) -> Ledger {
    Ledger {
        added: urns(added),
        latest: urns(latest),
        removed: urns(removed),
    }
}

#[test]
fn key_ignores_case_and_spaces() {
    assert_eq!(
        key(&track(" Daft Punk", "One More Time ")),
        key(&track("daft punk", "one more time"))
    );
    assert_ne!(key(&track("a", "b")), key(&track("b", "a")));
}

#[test]
fn fresh_skips_seen_and_repeats_inside_the_list() {
    let tracks = vec![
        track("A", "One"),
        track("B", "Two"),
        track("a", "one"),
        track("C", "Three"),
    ];
    let seen = set(&[&key(&track("B", "Two"))]);
    let labels: Vec<String> = fresh(&tracks, &seen).iter().map(|t| t.label()).collect();
    assert_eq!(labels, vec!["A - One", "C - Three"]);
}

#[test]
fn a_urn_removed_by_the_user_is_marked_and_never_returns() {
    let current = set(&["soundcloud:tracks:1"]);
    let next = reconcile(
        ledger(&["soundcloud:tracks:1", "soundcloud:tracks:2"], &[], &[]),
        &current,
    );
    assert_eq!(next.removed, urns(&["soundcloud:tracks:2"]));
    assert_eq!(next.added, urns(&["soundcloud:tracks:1"]));

    let matched = vec![
        Some("soundcloud:tracks:2".to_string()),
        Some("soundcloud:tracks:3".to_string()),
    ];
    let out = appendable(matched, &next, &current);
    assert_eq!(out, urns(&["soundcloud:tracks:3"]));
}

#[test]
fn removed_stays_removed_when_the_track_is_back_in_the_list_of_added() {
    let current = set(&[]);
    let first = reconcile(ledger(&["soundcloud:tracks:2"], &[], &[]), &current);
    let second = reconcile(ledger(&[], &[], &["soundcloud:tracks:2"]), &current);
    assert_eq!(first.removed, second.removed);
    let again = reconcile(
        ledger(&["soundcloud:tracks:2"], &[], &["soundcloud:tracks:2"]),
        &current,
    );
    assert_eq!(again.removed, urns(&["soundcloud:tracks:2"]));
}

#[test]
fn nothing_is_appended_twice() {
    let current = set(&["soundcloud:tracks:1"]);
    let none = ledger(&[], &[], &[]);
    let matched = vec![
        Some("soundcloud:tracks:1".to_string()),
        Some("soundcloud:tracks:4".to_string()),
        None,
        Some("soundcloud:tracks:4".to_string()),
    ];
    assert_eq!(
        appendable(matched, &none, &current),
        urns(&["soundcloud:tracks:4"])
    );
}

#[test]
fn tracks_just_appended_get_one_sync_of_grace() {
    let lagging = reconcile(ledger(&[], &["soundcloud:tracks:5"], &[]), &set(&[]));
    assert!(lagging.removed.is_empty());
    assert!(lagging.added.is_empty());
    let landed = reconcile(
        ledger(&[], &["soundcloud:tracks:5"], &[]),
        &set(&["soundcloud:tracks:5"]),
    );
    assert_eq!(landed.added, urns(&["soundcloud:tracks:5"]));
}

#[test]
fn only_changing_sources_can_sync() {
    let link = |url: &str| ImportRequest::Link {
        url: url.into(),
        token: None,
    };
    assert!(syncable(&link(
        "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M"
    )));
    assert!(!syncable(&link(
        "https://open.spotify.com/album/4aawyAB9vmqN3uQ7FjRGTy"
    )));
    assert!(!syncable(&link(
        "https://open.spotify.com/track/4cOdK2wGLETKBW3PvgPWqT"
    )));
    assert!(syncable(&link(
        "https://www.youtube.com/playlist?list=PLFgquLnL59alCl_2TQvOiD5Vgm1hCaGSI"
    )));
    assert!(!syncable(&link("https://youtu.be/dQw4w9WgXcQ")));
    assert!(!syncable(&link("https://music.yandex.ru/album/3389008")));
    assert!(!syncable(&ImportRequest::Text {
        text: "A - B".into()
    }));
    assert!(syncable(&ImportRequest::YmLikes {
        token: Some("t".into())
    }));
}

#[test]
fn backoff_doubles_and_caps_at_interval() {
    let timing = Timing::default();
    assert_eq!(backoff_ms(1, &timing), 15 * 60 * 1000);
    assert_eq!(backoff_ms(2, &timing), 30 * 60 * 1000);
    assert_eq!(backoff_ms(3, &timing), 60 * 60 * 1000);
    assert_eq!(backoff_ms(10, &timing), 6 * 60 * 60 * 1000);
}

#[test]
fn plan_append_fills_existing_chunks_then_opens_new_ones() {
    let chunks = vec![ChunkSlot {
        urn: "pl:1".into(),
        count: 499,
    }];
    let steps = plan_append("Mix", &chunks, &urns(&["t1", "t2", "t3"]));
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].urn.as_deref(), Some("pl:1"));
    assert_eq!(steps[0].urns, urns(&["t1"]));
    assert_eq!(steps[1].urn, None);
    assert_eq!(steps[1].title, "Mix 2");
    assert_eq!(steps[1].urns, urns(&["t2", "t3"]));
}
