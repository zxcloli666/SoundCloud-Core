use std::time::Duration;

use super::{Paging, Plan, at, of};
use crate::keys::{ItemKind, ListKey, MIN_QUERY, word};
use crate::kinds::{SearchMode, SearchSource, StripKind};

const SEARCH_STALE: Duration = Duration::from_secs(2 * 60);
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);
const VIBE_TIMEOUT: Duration = Duration::from_secs(30);
const SEARCH_PAGE: usize = 20;
const STRIP: usize = 8;
const LYRICS_PAGE: usize = 12;
const VIBE_LIMIT: usize = 48;
const SEARCH_WAVE_BATCH: usize = 8;
const CATALOG_PAGE: usize = 80;
const CATALOG_PAGES: usize = 5;
const CATALOG_STALE: Duration = Duration::from_secs(60);
const TAGS_STALE: Duration = Duration::from_secs(5 * 60);
const SPOTLIGHT_STALE: Duration = Duration::from_secs(5 * 60);
const FEED_STALE: Duration = Duration::from_secs(10 * 60);
const RELATED_STALE: Duration = Duration::from_secs(2 * 60);
const CLUSTER_STALE: Duration = Duration::from_secs(30);
const MOMENTS_BATCH: usize = 8;
const TEASER_STALE: Duration = Duration::from_secs(10 * 60);
const RELEASES_STALE: Duration = Duration::from_secs(5 * 60);

impl ListKey {
    pub(super) fn discovery(&self) -> Plan {
        use ItemKind::{CatalogAlbum, CatalogArtist, Page, Playlist, Track, User};
        use Paging::{First, Idle, Own, Pages, Seeds, Single, Wave};
        let short = self
            .query()
            .is_some_and(|q| q.trim().chars().count() < MIN_QUERY);
        if short {
            return of(String::new(), Idle, Track, None);
        }
        match self {
            Self::SearchTracks { mode, q, user } => {
                let (path, paging) = match mode {
                    SearchMode::Catalog => ("/search/db/tracks", Pages(SEARCH_PAGE)),
                    SearchMode::Soundcloud => ("/tracks", Pages(SEARCH_PAGE)),
                    SearchMode::Vibe => ("/search/vibe", Single),
                };
                let mut plan = searched(of(path.into(), paging, Track, Some(SEARCH_STALE)), q);
                match mode {
                    SearchMode::Vibe => {
                        plan.query.push(("limit", VIBE_LIMIT.to_string()));
                        plan.timeout = Some(VIBE_TIMEOUT);
                    }
                    SearchMode::Catalog => with_user(&mut plan, user),
                    SearchMode::Soundcloud => {}
                }
                plan
            }
            Self::SearchPlaylists { q, user } => {
                let plan = of(
                    "/search/db/playlists".into(),
                    Pages(SEARCH_PAGE),
                    Playlist,
                    Some(SEARCH_STALE),
                );
                let mut plan = searched(plan, q);
                with_user(&mut plan, user);
                plan
            }
            Self::SearchStrip { source, kind, q } => {
                let item = match (source, kind) {
                    (_, StripKind::Artists) => CatalogArtist,
                    (SearchSource::Catalog, StripKind::Albums) => CatalogAlbum,
                    (SearchSource::Soundcloud, StripKind::Albums) => Playlist,
                    (_, StripKind::Users) => User,
                    (_, StripKind::Playlists) => Playlist,
                };
                let size = if *kind == StripKind::Playlists {
                    SEARCH_PAGE
                } else {
                    STRIP
                };
                let plan = match (source, kind) {
                    (SearchSource::Catalog, _) => of(
                        format!("/search/db/{}", word(kind)),
                        First(size),
                        item,
                        Some(SEARCH_STALE),
                    ),
                    (SearchSource::Soundcloud, StripKind::Users) => {
                        of("/users".into(), First(size), item, Some(SEARCH_STALE))
                    }
                    (SearchSource::Soundcloud, StripKind::Albums | StripKind::Playlists) => {
                        let mut plan =
                            of("/playlists".into(), First(size), item, Some(SEARCH_STALE));
                        plan.query.push(("kind", word(kind)));
                        plan
                    }
                    (SearchSource::Soundcloud, _) => return of(String::new(), Idle, item, None),
                };
                searched(plan, q)
            }
            Self::SearchLyrics { q } => {
                let plan = of(
                    "/search/lyrics".into(),
                    Pages(LYRICS_PAGE),
                    Track,
                    Some(SEARCH_STALE),
                );
                let mut plan = searched(plan, q);
                plan.query.push(("mode", "text".into()));
                plan
            }
            Self::SearchWave { .. } => of(String::new(), Seeds(SEARCH_WAVE_BATCH), Track, None),
            Self::DiscoverArtists { sort, tag, q } => {
                let mut plan = catalog("/discover/artists", CatalogArtist);
                plan.query.push(("sort", word(sort)));
                optional(&mut plan, "tag", tag.clone());
                optional(&mut plan, "q", q.clone());
                plan
            }
            Self::DiscoverAlbums { sort, kind, q } => {
                let mut plan = catalog("/discover/albums", CatalogAlbum);
                plan.query.push(("sort", word(sort)));
                optional(&mut plan, "kind", kind.map(|kind| word(&kind)));
                optional(&mut plan, "q", q.clone());
                plan
            }
            Self::DiscoverAlbumFeed { kind } => {
                let path = "/discover/albums/feed".into();
                let mut plan = of(path, Single, Page, Some(FEED_STALE));
                optional(&mut plan, "kind", kind.map(|kind| word(&kind)));
                plan
            }
            Self::DiscoverYears {
                years,
                albums,
                kind,
            } => {
                let path = "/discover/albums/by-year".into();
                let mut plan = of(path, Single, Page, Some(CATALOG_STALE));
                plan.query.push(("years", years.to_string()));
                plan.query.push(("per_year", albums.to_string()));
                optional(&mut plan, "kind", kind.map(|kind| word(&kind)));
                plan
            }
            Self::DiscoverTags { limit } => {
                let mut plan = of("/discover/tags".into(), Single, Page, Some(TAGS_STALE));
                plan.query.push(("limit", limit.to_string()));
                plan
            }
            Self::DiscoverSpotlight { limit } => {
                let path = "/discover/spotlight".into();
                let mut plan = of(path, Single, Page, Some(SPOTLIGHT_STALE));
                optional(&mut plan, "limit", limit.map(|limit| limit.to_string()));
                plan
            }
            Self::DiscoverCharts { window, limit } => {
                let mut plan = of("/discover/charts".into(), Single, Page, Some(CATALOG_STALE));
                plan.query.push(("window", word(window)));
                optional(&mut plan, "limit", limit.map(|limit| limit.to_string()));
                plan
            }
            Self::DiscoverSummary => of(
                "/discover/summary".into(),
                Single,
                Page,
                Some(CATALOG_STALE),
            ),
            Self::DiscoverFeed => of(String::new(), Own, Track, Some(FEED_STALE)),
            Self::Related { urn, .. } => of(
                at("/tracks", urn, "/related"),
                Own,
                Track,
                Some(RELATED_STALE),
            ),
            Self::HomeWave => clusters("/recommendations".into()),
            Self::SimilarWave { urn } => clusters(at("/recommendations/similar", urn, "")),
            Self::ArtistWave { id } => clusters(at("/recommendations/artist", id, "")),
            Self::Moments { .. } => of(String::new(), Wave(MOMENTS_BATCH), Track, None),
            Self::MomentsTeaser => of(
                String::new(),
                Wave(MOMENTS_BATCH),
                Track,
                Some(TEASER_STALE),
            ),
            Self::Releases => of(String::new(), Own, Track, Some(RELEASES_STALE)),
            _ => of(String::new(), Idle, Track, None),
        }
    }
}

fn searched(mut plan: Plan, q: &str) -> Plan {
    plan.query.push(("q", q.to_owned()));
    plan.search = true;
    plan.timeout = Some(SEARCH_TIMEOUT);
    plan
}

fn with_user(plan: &mut Plan, user: &Option<String>) {
    optional(plan, "user_urn", user.clone());
}

fn optional(plan: &mut Plan, name: &'static str, value: Option<String>) {
    if let Some(value) = value.filter(|value| !value.is_empty()) {
        plan.query.push((name, value));
    }
}

fn catalog(path: &str, kind: ItemKind) -> Plan {
    of(
        path.into(),
        Paging::Catalog(CATALOG_PAGE, CATALOG_PAGES),
        kind,
        Some(CATALOG_STALE),
    )
}

fn clusters(path: String) -> Plan {
    of(path, Paging::Own, ItemKind::Track, Some(CLUSTER_STALE))
}
