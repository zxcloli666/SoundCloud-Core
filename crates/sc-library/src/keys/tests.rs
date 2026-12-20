use crate::kinds::{AlbumKind, AlbumSort, ArtistSort, DiscoverChartWindow, SearchMode};

use super::*;

#[test]
fn a_key_id_names_the_list_and_its_arguments() {
    let tracks = ListKey::ArtistTracks {
        id: "a1".into(),
        role: ArtistRole::Featured,
        sort: TracksSort::Recent,
    };
    assert_eq!(tracks.id(), "artist_tracks:a1:featured:recent");
    let snippets = ListKey::ArtistSnippets {
        id: "a1".into(),
        sort: TracksSort::Popular,
    };
    assert_eq!(snippets.id(), "artist_snippets:a1:popular");
    let stats = ListKey::Stats {
        period: StatsPeriod::Month,
        offset: -180,
    };
    assert_eq!(stats.family_key(), "list:stats:month:-180");
    let comments = ListKey::Comments {
        urn: "soundcloud:tracks:1".into(),
    };
    assert_eq!(comments.id(), "comments:soundcloud:tracks:1");
    assert_eq!(ListKey::Likes.id(), "likes");
}

#[test]
fn free_text_in_a_key_id_is_escaped() {
    let search = ListKey::SearchTracks {
        mode: SearchMode::Catalog,
        q: "a:b c".into(),
        user: None,
    };
    assert_eq!(search.id(), "search_tracks:catalog:a%3Ab%20c:");
    let discover = ListKey::DiscoverAlbums {
        sort: AlbumSort::Recent,
        kind: Some(AlbumKind::Ep),
        q: None,
    };
    assert_eq!(discover.id(), "discover_albums:recent:ep:");
    let feed = ListKey::DiscoverAlbumFeed {
        kind: Some(AlbumKind::Album),
    };
    assert_eq!(feed.id(), "discover_album_feed:album");
}

#[test]
fn a_normal_key_trims_search_and_drops_short_discover_queries() {
    let typed = ListKey::SearchLyrics {
        q: "  love ".into(),
    }
    .normal();
    assert_eq!(typed, ListKey::SearchLyrics { q: "love".into() });
    let short = ListKey::DiscoverArtists {
        sort: ArtistSort::Popular,
        tag: Some("all".into()),
        q: Some(" a ".into()),
    }
    .normal();
    assert_eq!(
        short,
        ListKey::DiscoverArtists {
            sort: ArtistSort::Popular,
            tag: None,
            q: None,
        }
    );
    let kept = ListKey::DiscoverAlbums {
        sort: AlbumSort::Az,
        kind: None,
        q: Some(" ab ".into()),
    }
    .normal();
    assert_eq!(
        kept,
        ListKey::DiscoverAlbums {
            sort: AlbumSort::Az,
            kind: None,
            q: Some("ab".into()),
        }
    );
}

#[test]
fn discover_charts_key_and_plan_match_contract() {
    let key = ListKey::DiscoverCharts {
        window: DiscoverChartWindow::D7,
        limit: Some(25),
    };
    assert_eq!(key.id(), "discover_charts:7d:25");
    let plan = key.plan();
    assert_eq!(plan.path, "/discover/charts");
    assert_eq!(plan.kind, ItemKind::Page);
    assert_eq!(plan.stale, Some(std::time::Duration::from_secs(60)));
    assert_eq!(
        plan.query,
        vec![("window", "7d".into()), ("limit", "25".into())]
    );
}

#[test]
fn discover_charts_page_parses_response() {
    let key = ListKey::DiscoverCharts {
        window: DiscoverChartWindow::H24,
        limit: None,
    };
    let raw = serde_json::json!({
        "window": "24h",
        "computed_at": "2026-12-21T00:00:00Z",
        "items": [{
            "rank": 1,
            "prev_rank": 3,
            "unique_listeners": 420,
            "capped_plays": 690,
            "track": { "urn": "soundcloud:tracks:1", "title": "Track" }
        }]
    });
    let (items, page) = crate::pages::single(&key, raw).expect("charts page parses");
    assert!(items.is_empty());
    match page {
        crate::PageData::Charts { charts } => {
            assert_eq!(charts.window, "24h");
            assert_eq!(charts.computed_at.as_deref(), Some("2026-12-21T00:00:00Z"));
            assert_eq!(charts.items.len(), 1);
            assert_eq!(charts.items[0].rank, 1);
            assert_eq!(charts.items[0].prev_rank, Some(3));
            assert_eq!(charts.items[0].unique_listeners, 420);
            assert_eq!(charts.items[0].capped_plays, 690);
        }
        other => panic!("unexpected page: {other:?}"),
    }
}
