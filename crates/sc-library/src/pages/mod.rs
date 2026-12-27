mod album;
mod artist;
mod artist_groups;
pub(crate) mod aura;
pub(crate) mod catalog;
pub(crate) mod stats;
pub(crate) mod wave;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ts_rs::TS;

use crate::items::{Item, parse_all};
use crate::keys::{ItemKind, ListKey};

pub use album::{Album, AlbumArtist};
pub use artist::{Artist, ArtistAlbum, ArtistScAccount, ArtistSocial, ArtistStar, RelatedArtist};
pub use artist_groups::{YearAlbums, YearTracks, group_albums_by_year, group_tracks_by_year};
pub use aura::{Aura, AuraPalette, aura_presets, resolve_aura};
pub use catalog::{
    AlbumFeedPage, AlbumFeedShelf, CatalogAlbum, CatalogAlbumArtist, CatalogArtist, CatalogTag,
    DiscoverChartItem, DiscoverChartResponse, DiscoverSummary, SpotlightItem, YearBucket,
};
pub use stats::{
    ListenerKind, RECAP_MIN_PLAYS, RecapRhythm, RecapSlideKind, RecapSummary, Rhythm, Stats,
    StatsDelta, StatsTotals, StatsUnit, TimelineBar, TopArtist, TopTrack, build_recap,
    recap_window_year,
};
pub use wave::{Cluster, ClusterId, ClusterNeighbor, GenreShelf, WaveTrouble};

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(tag = "page", rename_all = "snake_case")]
pub enum PageData {
    Artist {
        artist: Artist,
    },
    Album {
        album: Album,
    },
    ArtistAlbums {
        albums: Vec<ArtistAlbum>,
    },
    Star {
        star: ArtistStar,
    },
    Aura {
        aura: Aura,
    },
    Stats {
        stats: Box<Stats>,
    },
    Vibe {
        genres: Vec<String>,
        preparing: bool,
        slow: bool,
    },
    Lyrics {
        lines: wave::Lines,
    },
    AlbumFeed {
        feed: AlbumFeedPage,
    },
    Years {
        buckets: Vec<YearBucket>,
    },
    Tags {
        tags: Vec<CatalogTag>,
    },
    Spotlight {
        items: Vec<SpotlightItem>,
    },
    Summary {
        summary: DiscoverSummary,
    },
    Charts {
        charts: DiscoverChartResponse,
    },
    #[ts(optional_fields = nullable)]
    Clusters {
        clusters: Vec<Cluster>,
        trouble: Option<WaveTrouble>,
    },
    Feed {
        genres: Vec<GenreShelf>,
    },
    Releases {
        heard: Vec<String>,
        #[serde(default)]
        entries: Vec<crate::discovery::releases_model::ReleaseEntry>,
    },
}

impl PageData {
    pub(crate) fn urns(&self) -> Vec<String> {
        match self {
            Self::Clusters { clusters, .. } => clusters
                .iter()
                .flat_map(|cluster| cluster.tracks.iter().cloned())
                .collect(),
            Self::Feed { genres } => genres
                .iter()
                .flat_map(|shelf| shelf.tracks.iter().cloned())
                .collect(),
            _ => Vec::new(),
        }
    }
}

pub(crate) fn single(key: &ListKey, mut value: Value) -> Option<(Vec<Item>, PageData)> {
    let page = match key {
        ListKey::Artist { .. } => {
            let tracks = take(&mut value, "popular_tracks");
            let artist = decode(value)?;
            return Some((
                parse_all(ItemKind::Track, tracks),
                PageData::Artist { artist },
            ));
        }
        ListKey::Album { .. } => {
            let tracks = take(&mut value, "tracks");
            let album = decode(value)?;
            return Some((
                parse_all(ItemKind::Track, tracks),
                PageData::Album { album },
            ));
        }
        ListKey::ArtistAlbums { .. } => PageData::ArtistAlbums {
            albums: decode(value)?,
        },
        ListKey::ArtistStar { .. } => PageData::Star {
            star: decode(value)?,
        },
        ListKey::UserAura { .. } => PageData::Aura {
            aura: decode(value).unwrap_or_default(),
        },
        ListKey::Stats { .. } => PageData::Stats {
            stats: Box::new(decode::<stats::RawStats>(value)?.build()),
        },
        ListKey::DiscoverAlbumFeed { .. } => PageData::AlbumFeed {
            feed: decode(value)?,
        },
        ListKey::DiscoverYears { .. } => PageData::Years {
            buckets: decode::<catalog::Buckets>(value)?.buckets,
        },
        ListKey::DiscoverTags { .. } => PageData::Tags {
            tags: decode::<catalog::Listed<CatalogTag>>(value)?.items,
        },
        ListKey::DiscoverSpotlight { .. } => PageData::Spotlight {
            items: decode::<catalog::Listed<SpotlightItem>>(value)?.items,
        },
        ListKey::DiscoverSummary => PageData::Summary {
            summary: decode(value)?,
        },
        ListKey::DiscoverCharts { .. } => PageData::Charts {
            charts: decode(value)?,
        },
        _ => return None,
    };
    Some((Vec::new(), page))
}

fn take(value: &mut Value, field: &str) -> Vec<Value> {
    match value.get_mut(field).map(Value::take) {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

fn decode<T: DeserializeOwned>(value: Value) -> Option<T> {
    match serde_json::from_value(value) {
        Ok(page) => Some(page),
        Err(error) => {
            tracing::warn!("[Library] page data does not parse: {error}");
            None
        }
    }
}
