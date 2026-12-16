use crate::kinds::{AlbumKind, AlbumSort, ArtistSort, SearchMode};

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
