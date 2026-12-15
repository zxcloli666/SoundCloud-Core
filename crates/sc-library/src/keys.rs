use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::kinds::{AlbumKind, AlbumSort, ArtistSort, SearchMode, SearchSource, StripKind};

pub const LIST_FAMILY: &str = "list:";

const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'!')
    .remove(b'~')
    .remove(b'*')
    .remove(b'\'')
    .remove(b'(')
    .remove(b')');

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(tag = "list", rename_all = "camelCase")]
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
#[serde(rename_all = "camelCase")]
pub enum ArtistRole {
    Primary,
    Featured,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum TracksSort {
    Popular,
    Recent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub enum StatsPeriod {
    Week,
    Month,
    Year,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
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

impl ListKey {
    pub fn id(&self) -> String {
        let mut parts = vec![self.name().to_string()];
        parts.extend(self.args());
        parts.join(":")
    }

    pub fn family_key(&self) -> String {
        format!("{LIST_FAMILY}{}", self.id())
    }

    pub fn urn(&self) -> Option<&str> {
        match self {
            Self::Track { urn }
            | Self::User { urn }
            | Self::UserExtra { urn }
            | Self::Playlist { urn }
            | Self::PlaylistTracks { urn }
            | Self::UserTracks { urn }
            | Self::UserPopular { urn }
            | Self::UserPlaylists { urn }
            | Self::UserLikes { urn }
            | Self::UserFollowings { urn }
            | Self::UserFollowers { urn }
            | Self::Favoriters { urn }
            | Self::Comments { urn }
            | Self::TimedComments { urn }
            | Self::PlaylistsWith { urn }
            | Self::PlaylistHead { urn }
            | Self::UserAura { urn } => Some(urn),
            _ => None,
        }
    }

    fn args(&self) -> Vec<String> {
        if let Some(urn) = self.urn() {
            return vec![urn.to_string()];
        }
        match self {
            Self::Artist { id }
            | Self::ArtistCovers { id }
            | Self::ArtistAlbums { id }
            | Self::ArtistStar { id }
            | Self::Album { id } => vec![id.clone()],
            Self::ArtistTracks { id, role, sort } => {
                vec![id.clone(), word(role), word(sort)]
            }
            Self::ArtistSnippets { id, sort } => {
                vec![id.clone(), word(sort)]
            }
            Self::Stats { period, offset } => vec![word(period), offset.to_string()],
            Self::SearchTracks { mode, q, user } => {
                vec![
                    word(mode),
                    segment(q),
                    segment(user.as_deref().unwrap_or_default()),
                ]
            }
            Self::SearchPlaylists { q, user } => {
                vec![segment(q), segment(user.as_deref().unwrap_or_default())]
            }
            Self::SearchStrip { source, kind, q } => vec![word(source), word(kind), segment(q)],
            Self::SearchLyrics { q } => vec![segment(q)],
            Self::SearchWave { mode, q } => vec![word(mode), segment(q)],
            Self::DiscoverArtists { sort, tag, q } => vec![
                word(sort),
                segment(tag.as_deref().unwrap_or_default()),
                segment(q.as_deref().unwrap_or_default()),
            ],
            Self::DiscoverAlbums { sort, kind, q } => vec![
                word(sort),
                kind.map(|kind| word(&kind)).unwrap_or_default(),
                segment(q.as_deref().unwrap_or_default()),
            ],
            Self::DiscoverAlbumFeed { kind } => {
                vec![kind.map(|kind| word(&kind)).unwrap_or_default()]
            }
            Self::DiscoverYears {
                years,
                albums,
                kind,
            } => vec![
                years.to_string(),
                albums.to_string(),
                kind.map(|kind| word(&kind)).unwrap_or_default(),
            ],
            Self::DiscoverTags { limit } => vec![limit.to_string()],
            Self::DiscoverSpotlight { limit } => {
                vec![limit.map(|limit| limit.to_string()).unwrap_or_default()]
            }
            Self::Related { urn, limit } => vec![urn.clone(), limit.to_string()],
            Self::SimilarWave { urn } => vec![urn.clone()],
            Self::ArtistWave { id } => vec![id.clone()],
            Self::Moments { start } => vec![start.clone().unwrap_or_default()],
            _ => Vec::new(),
        }
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            Self::Likes => "likes",
            Self::LikedPlaylists => "liked_playlists",
            Self::MyPlaylists => "my_playlists",
            Self::Followings => "followings",
            Self::FollowingTracks => "following_tracks",
            Self::Dislikes => "dislikes",
            Self::Superlikes => "superlikes",
            Self::History => "history",
            Self::Featured => "featured",
            Self::Track { .. } => "track",
            Self::User { .. } => "user",
            Self::UserExtra { .. } => "user_extra",
            Self::Playlist { .. } => "playlist",
            Self::PlaylistTracks { .. } => "playlist_tracks",
            Self::UserTracks { .. } => "user_tracks",
            Self::UserPopular { .. } => "user_popular",
            Self::UserPlaylists { .. } => "user_playlists",
            Self::UserLikes { .. } => "user_likes",
            Self::UserFollowings { .. } => "user_followings",
            Self::UserFollowers { .. } => "user_followers",
            Self::Favoriters { .. } => "favoriters",
            Self::Comments { .. } => "comments",
            Self::TimedComments { .. } => "timed_comments",
            Self::PlaylistsWith { .. } => "playlists_with",
            Self::PlaylistHead { .. } => "playlist_head",
            Self::UserAura { .. } => "user_aura",
            Self::Artist { .. } => "artist",
            Self::ArtistTracks { .. } => "artist_tracks",
            Self::ArtistSnippets { .. } => "artist_snippets",
            Self::ArtistCovers { .. } => "artist_covers",
            Self::ArtistAlbums { .. } => "artist_albums",
            Self::ArtistStar { .. } => "artist_star",
            Self::Album { .. } => "album",
            Self::Stats { .. } => "stats",
            Self::SearchTracks { .. } => "search_tracks",
            Self::SearchPlaylists { .. } => "search_playlists",
            Self::SearchStrip { .. } => "search_strip",
            Self::SearchLyrics { .. } => "search_lyrics",
            Self::SearchWave { .. } => "search_wave",
            Self::DiscoverArtists { .. } => "discover_artists",
            Self::DiscoverAlbums { .. } => "discover_albums",
            Self::DiscoverAlbumFeed { .. } => "discover_album_feed",
            Self::DiscoverYears { .. } => "discover_years",
            Self::DiscoverTags { .. } => "discover_tags",
            Self::DiscoverSpotlight { .. } => "discover_spotlight",
            Self::DiscoverSummary => "discover_summary",
            Self::DiscoverFeed => "discover_feed",
            Self::Related { .. } => "related",
            Self::HomeWave => "home_wave",
            Self::SimilarWave { .. } => "similar_wave",
            Self::ArtistWave { .. } => "artist_wave",
            Self::Moments { .. } => "moments",
            Self::MomentsTeaser => "moments_teaser",
            Self::Releases => "releases",
        }
    }

    pub fn normal(self) -> Self {
        match self {
            Self::SearchTracks { mode, q, user } => Self::SearchTracks {
                mode,
                q: q.trim().to_owned(),
                user,
            },
            Self::SearchPlaylists { q, user } => Self::SearchPlaylists {
                q: q.trim().to_owned(),
                user,
            },
            Self::SearchStrip { source, kind, q } => Self::SearchStrip {
                source,
                kind,
                q: q.trim().to_owned(),
            },
            Self::SearchLyrics { q } => Self::SearchLyrics {
                q: q.trim().to_owned(),
            },
            Self::SearchWave { mode, q } => Self::SearchWave {
                mode,
                q: q.trim().to_owned(),
            },
            Self::DiscoverArtists { sort, tag, q } => Self::DiscoverArtists {
                sort,
                tag: tag.filter(|tag| !tag.is_empty() && tag != "all"),
                q: discover_query(q),
            },
            Self::DiscoverAlbums { sort, kind, q } => Self::DiscoverAlbums {
                sort,
                kind,
                q: discover_query(q),
            },
            other => other,
        }
    }

    pub(crate) fn query(&self) -> Option<&str> {
        match self {
            Self::SearchTracks { q, .. }
            | Self::SearchPlaylists { q, .. }
            | Self::SearchStrip { q, .. }
            | Self::SearchLyrics { q }
            | Self::SearchWave { q, .. } => Some(q),
            _ => None,
        }
    }

    pub(crate) fn wave_seed(&self) -> Option<sc_player::WaveSeed> {
        use sc_player::WaveSeed;
        match self {
            Self::HomeWave | Self::Moments { .. } | Self::MomentsTeaser => Some(WaveSeed::User),
            Self::SimilarWave { urn } => Some(WaveSeed::Track(urn.clone())),
            Self::ArtistWave { id } => Some(WaveSeed::Artist(id.clone())),
            _ => None,
        }
    }

    pub(crate) fn feed(&self) -> bool {
        matches!(
            self,
            Self::DiscoverFeed
                | Self::Related { .. }
                | Self::HomeWave
                | Self::SimilarWave { .. }
                | Self::ArtistWave { .. }
                | Self::Moments { .. }
                | Self::MomentsTeaser
                | Self::SearchWave { .. }
                | Self::Releases
        )
    }

    pub(crate) fn tasteful(&self) -> bool {
        matches!(
            self,
            Self::HomeWave
                | Self::SimilarWave { .. }
                | Self::ArtistWave { .. }
                | Self::Moments { .. }
                | Self::MomentsTeaser
                | Self::SearchWave { .. }
        )
    }
}

pub const MIN_QUERY: usize = 2;

fn discover_query(q: Option<String>) -> Option<String> {
    let q = q?;
    let trimmed = q.trim();
    (trimmed.chars().count() >= MIN_QUERY).then(|| trimmed.to_owned())
}

pub(crate) fn word(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

pub(crate) fn segment(value: &str) -> String {
    utf8_percent_encode(value, COMPONENT).to_string()
}

#[cfg(test)]
mod tests {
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
}
