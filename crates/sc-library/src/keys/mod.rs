mod format;
mod ops;
#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::kinds::{
    AlbumKind, AlbumSort, ArtistSort, DiscoverChartWindow, SearchMode, SearchSource, StripKind,
};

pub(crate) use format::{segment, word};

pub const LIST_FAMILY: &str = "list:";
pub const MIN_QUERY: usize = 2;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "list", rename_all = "snake_case")]
pub enum ListKey {
    Likes,
    LikedPlaylists,
    MyPlaylists,
    Followings,
    FollowingTracks,
    Dislikes,
    Superlikes,
    History,
    Featured,
    Track {
        urn: String,
    },
    User {
        urn: String,
    },
    UserExtra {
        urn: String,
    },
    Playlist {
        urn: String,
    },
    PlaylistTracks {
        urn: String,
    },
    UserTracks {
        urn: String,
    },
    UserPopular {
        urn: String,
    },
    UserPlaylists {
        urn: String,
    },
    UserLikes {
        urn: String,
    },
    UserFollowings {
        urn: String,
    },
    UserFollowers {
        urn: String,
    },
    Favoriters {
        urn: String,
    },
    Comments {
        urn: String,
    },
    TimedComments {
        urn: String,
    },
    PlaylistsWith {
        urn: String,
    },
    PlaylistHead {
        urn: String,
    },
    UserAura {
        urn: String,
    },
    Artist {
        id: String,
    },
    ArtistTracks {
        id: String,
        role: ArtistRole,
        sort: TracksSort,
    },
    ArtistSnippets {
        id: String,
        sort: TracksSort,
    },
    ArtistCovers {
        id: String,
    },
    ArtistAlbums {
        id: String,
    },
    ArtistStar {
        id: String,
    },
    Album {
        id: String,
    },
    Stats {
        period: StatsPeriod,
        offset: i32,
    },
    SearchTracks {
        mode: SearchMode,
        q: String,
        #[serde(default)]
        #[ts(optional)]
        user: Option<String>,
    },
    SearchPlaylists {
        q: String,
        #[serde(default)]
        #[ts(optional)]
        user: Option<String>,
    },
    SearchStrip {
        source: SearchSource,
        kind: StripKind,
        q: String,
    },
    SearchLyrics {
        q: String,
    },
    SearchWave {
        mode: SearchMode,
        q: String,
    },
    DiscoverArtists {
        sort: ArtistSort,
        #[serde(default)]
        #[ts(optional)]
        tag: Option<String>,
        #[serde(default)]
        #[ts(optional)]
        q: Option<String>,
    },
    DiscoverAlbums {
        sort: AlbumSort,
        #[serde(default)]
        #[ts(optional)]
        kind: Option<AlbumKind>,
        #[serde(default)]
        #[ts(optional)]
        q: Option<String>,
    },
    DiscoverAlbumFeed {
        #[serde(default)]
        #[ts(optional)]
        kind: Option<AlbumKind>,
    },
    DiscoverYears {
        years: u32,
        albums: u32,
        #[serde(default)]
        #[ts(optional)]
        kind: Option<AlbumKind>,
    },
    DiscoverTags {
        limit: u32,
    },
    DiscoverSpotlight {
        #[serde(default)]
        #[ts(optional)]
        limit: Option<u32>,
    },
    DiscoverCharts {
        window: DiscoverChartWindow,
        #[serde(default)]
        #[ts(optional)]
        limit: Option<u16>,
    },
    DiscoverSummary,
    DiscoverFeed,
    Related {
        urn: String,
        limit: u32,
    },
    HomeWave,
    SimilarWave {
        urn: String,
    },
    ArtistWave {
        id: String,
    },
    Moments {
        #[serde(default)]
        #[ts(optional)]
        start: Option<String>,
    },
    MomentsTeaser,
    Releases,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ArtistRole {
    Primary,
    Featured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum TracksSort {
    Popular,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum StatsPeriod {
    Week,
    Month,
    Year,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ItemKind {
    Track,
    User,
    Playlist,
    History,
    UserExtra,
    Comment,
    Urn,
    Page,
    CatalogArtist,
    CatalogAlbum,
}
