use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Serialize;

use super::{LIST_FAMILY, ListKey};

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
            Self::DiscoverCharts { window, limit } => vec![
                word(window),
                limit.map(|limit| limit.to_string()).unwrap_or_default(),
            ],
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
            Self::DiscoverCharts { .. } => "discover_charts",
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
